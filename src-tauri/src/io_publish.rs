//! Real native Import (all 19 [`brulion_io`] importers), Export (all [`brulion_io`] exporters
//! including Markdown, Obsidian, Logseq, HTML, Paper/Print HTML, DOCX, Pandoc, JSON, ICS, OPML,
//! and Tasks CSV), and Static Site Publishing with optional PBKDF2-HMAC-SHA256 + AES-256-GCM
//! (`BRL1`) password protection ([`brulion_publish`]).
//!
//! Every blocking disk, archive, indexing, export, and cryptographic operation runs off the async
//! executor via [`tauri::async_runtime::spawn_blocking`] so the webview stays responsive on both
//! desktop and Android. All file paths are strictly validated against path traversal and symlink
//! escapes, and publish passwords are never logged or persisted.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::collections::HashSet;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use brulion_app_shell::io_bridge::{analyze_csv_input_files, dto_to_csv_options};
use brulion_app_shell::{
    CsvImportOptionsDto, IoCsvAnalysisResult, PaperPdfOptions, PaperPdfRenderer, ShellEvent,
    VaultChangeReason,
};
use brulion_crypto::{Base64Mode, decode_base64, encode_base64, sha256_hex};
use brulion_extensions::events::Origin;
use brulion_github::{FILE_MODE, FileChange, HostKind as GhHostKind, RepoId, blob_sha, make_host};
use brulion_index::{Links, VaultIndex, reads_text};
use brulion_io::exportdocx::paper_file_name;
use brulion_io::exporter::{
    ExportInput, ExportResult, ExportedFile, Exporter, ExporterRegistry, HtmlSiteOptions,
    prepare_export_input, run_export,
};
use brulion_io::exporters::html_site_files;
use brulion_io::exportpaper::exporters_with_paper;
use brulion_io::files::{FileEntry, InputFile};
use brulion_io::importer::{
    ExistsFn, ImportOptions, append_imported, is_allowed_config_import_path, run_import,
};
use brulion_io::importers::builtin_registry;
use brulion_io::importutil::path_key;
use brulion_io::paperdoc::{PAPER_STYLE_SHEET, PaperDocument, paper_layout};
use brulion_io::papersize::{PaperSize, paper_size_from_id};
use brulion_io::staging::is_staged_kind;
use brulion_notebook::{EncryptedDays, dialect_config};
use brulion_publish::manifest::{
    ManifestFile, PublishManifest, manifest_from_json, manifest_to_json,
};
use brulion_publish::messages::{error_text, published_footer};
use brulion_publish::protect::{PROTECT_ITERATIONS, SiteProtection, lock_texts, protect_site};
use brulion_publish::publisher::{PublishCredentials, PublishReport, Publisher};
use brulion_publish::selection::{
    ItemKind, PublishItem, PublishScope, is_encrypted_file, is_hidden_path, select_files,
    strip_encrypted,
};
use brulion_publish::site::{SiteBuild, SiteInput, build_site, files_to_read};
use brulion_publish::target::{
    PublishTarget, SiteContent, TargetKind, default_pages_url, ensure_protect_salt, identity,
    local_time, new_target_id,
};
use brulion_qt::from_utf8;
use brulion_qtjson::{
    JsonFormat, Object as QtJsonObject, Value as QtJsonValue, parse as parse_qt_json, to_json,
};
use brulion_qurl::Url;
use brulion_util::paths as vault_paths;
use brulion_vault::{StdFs, SystemClock, Vault, VaultClock, VaultFs};
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use walkdir::WalkDir;

use crate::backend::{AppBackend, SystemHostClock};
use crate::integrations::ReqwestHostHttp;
use crate::paths::{
    GitHostKind, PersistedPublishTarget, SKIPPED_DIRS, SavedPublishTargetKind, TEMP_PREFIX, io_err,
    load_publish_targets, normalize_rel, normalize_root_str, rel_from_abs, resolve_entry,
    save_publish_targets, validate_root, vault_state_path,
};
use crate::rpc::SHELL_EVENT;
use crate::sync::{SyncEventLoop, build_http_client};

/// Default subfolder inside the vault used when `targetFolder` is omitted on import.
const DEFAULT_IMPORT_TARGET_FOLDER: &str = "Imported";

/// Maximum non-archive single file size read directly into memory during import (64 MiB).
const MAX_IN_MEMORY_IMPORT_BYTES: u64 = 64 * 1024 * 1024;

/// Threshold above which staged media attachments are passed on disk instead of loaded into RAM.
const STAGED_MEDIA_THRESHOLD_BYTES: u64 = 8 * 1024 * 1024;

/// Maximum number of sample output paths included in `PublishPreviewResult`.
const MAX_PREVIEW_SAMPLE_PATHS: usize = 20;

/// Manifest file written alongside a folder-published static site (never contains passwords).
const PUBLISH_MANIFEST_FILE: &str = ".brulion-publish-manifest.json";

/// Monotonic sequence counter for atomic temporary file names.
static ATOMIC_WRITE_SEQ: AtomicU64 = AtomicU64::new(0);

// ---------------------------------------------------------------------------
// Public IPC DTOs
// ---------------------------------------------------------------------------

/// Metadata describing one built-in `brulion-io` importer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImporterCapabilityDto {
    pub id: String,
    pub name: String,
    pub description: String,
    pub extensions: Vec<String>,
    pub accepts_directory: bool,
    pub accepts_file: bool,
}

/// Metadata describing one built-in `brulion-io` exporter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExporterCapabilityDto {
    pub id: String,
    pub name: String,
    pub description: String,
    pub default_extension: String,
    pub produces_directory: bool,
}

/// Full list of real importers and exporters available in the native Tauri shell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IoCapabilitiesDto {
    pub importers: Vec<ImporterCapabilityDto>,
    pub exporters: Vec<ExporterCapabilityDto>,
}

/// Request payload for `io_run_import`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportRunRequest {
    pub importer_id: String,
    pub source_path: String,
    #[serde(default)]
    pub target_folder: Option<String>,
    #[serde(default)]
    pub dry_run: bool,
    #[serde(default)]
    pub csv_options: Option<CsvImportOptionsDto>,
}

/// Result payload returned by `io_run_import` and cloud import commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportRunResult {
    pub importer_id: String,
    #[serde(default)]
    pub dry_run: bool,
    pub imported_pages: usize,
    pub imported_assets: usize,
    #[serde(default)]
    pub imported_config_files: usize,
    pub skipped: usize,
    #[serde(default)]
    pub sample_paths: Vec<String>,
    pub warnings: Vec<String>,
    pub target_folder: String,
}

/// Request payload for `io_analyze_csv_file`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalyzeCsvFileRequest {
    pub source_path: String,
    #[serde(default)]
    pub flavor: Option<String>,
    #[serde(default)]
    pub options: Option<CsvImportOptionsDto>,
}

/// Request payload for `io_run_export` (password redacted from `Debug` output).
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportRunRequest {
    pub exporter_id: String,
    pub destination_path: String,
    #[serde(default)]
    pub page_ids: Vec<String>,
    #[serde(default)]
    pub paper_size: Option<String>,
    #[serde(default)]
    pub margin_mm: Option<f32>,
    #[serde(default)]
    pub include_toc: Option<bool>,
    #[serde(default)]
    pub page_numbers: Option<bool>,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub password_hint: Option<String>,
}

impl fmt::Debug for ExportRunRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExportRunRequest")
            .field("exporter_id", &self.exporter_id)
            .field("destination_path", &self.destination_path)
            .field("page_ids", &self.page_ids)
            .field("paper_size", &self.paper_size)
            .field("margin_mm", &self.margin_mm)
            .field("include_toc", &self.include_toc)
            .field("page_numbers", &self.page_numbers)
            .field(
                "has_password",
                &self.password.as_deref().is_some_and(|p| !p.is_empty()),
            )
            .finish()
    }
}

/// Result payload returned by `io_run_export`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportRunResult {
    pub exporter_id: String,
    pub files_written: usize,
    pub total_bytes: u64,
    pub output_path: String,
    pub warnings: Vec<String>,
}

/// Scope selector for static site publishing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PublishScopeKind {
    #[default]
    Vault,
    Page,
    Tag,
}

const fn default_true() -> bool {
    true
}

/// Request payload for `publish_preview`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishRequest {
    #[serde(default)]
    pub scope: PublishScopeKind,
    #[serde(default)]
    pub page_id: Option<String>,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub site_title: String,
    #[serde(default = "default_true")]
    pub include_attachments: bool,
}

impl Default for PublishRequest {
    fn default() -> Self {
        Self {
            scope: PublishScopeKind::Vault,
            page_id: None,
            tag: None,
            site_title: String::new(),
            include_attachments: true,
        }
    }
}

/// Dry-run preview summary returned by `publish_preview`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishPreviewResult {
    pub page_count: usize,
    pub asset_count: usize,
    pub total_bytes: u64,
    pub excluded_count: usize,
    pub sample_paths: Vec<String>,
}

/// Request payload for `publish_to_folder` (password is redacted from `Debug` output).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishFolderRequest {
    pub destination_dir: String,
    #[serde(default)]
    pub scope: PublishScopeKind,
    #[serde(default)]
    pub page_id: Option<String>,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub site_title: String,
    #[serde(default = "default_true")]
    pub include_attachments: bool,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub password_hint: Option<String>,
}

impl Default for PublishFolderRequest {
    fn default() -> Self {
        Self {
            destination_dir: String::new(),
            scope: PublishScopeKind::Vault,
            page_id: None,
            tag: None,
            site_title: String::new(),
            include_attachments: true,
            password: None,
            password_hint: None,
        }
    }
}

impl fmt::Debug for PublishFolderRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PublishFolderRequest")
            .field("destination_dir", &self.destination_dir)
            .field("scope", &self.scope)
            .field("page_id", &self.page_id)
            .field("tag", &self.tag)
            .field("site_title", &self.site_title)
            .field("include_attachments", &self.include_attachments)
            .field(
                "has_password",
                &self.password.as_deref().is_some_and(|p| !p.is_empty()),
            )
            .field(
                "has_password_hint",
                &self
                    .password_hint
                    .as_deref()
                    .is_some_and(|h| !h.trim().is_empty()),
            )
            .finish()
    }
}

/// Result payload returned by `publish_to_folder`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishFolderResult {
    pub files_written: usize,
    pub total_bytes: u64,
    pub protected: bool,
    pub output_path: String,
    pub index_path: String,
    pub excluded_count: usize,
}

// ---------------------------------------------------------------------------
// Paper / Print-ready HTML exporter backed by `brulion_io::paperdoc`
// ---------------------------------------------------------------------------

struct PaperHtmlExporter;

impl Exporter for PaperHtmlExporter {
    fn id(&self) -> &str {
        "paper-html"
    }

    fn name(&self) -> String {
        "Paper / Print HTML".to_owned()
    }

    fn file_extension(&self) -> String {
        ".html".to_owned()
    }

    fn run(&self, input: &ExportInput) -> ExportResult {
        let prepared = prepare_export_input("html-single", input);
        let paper = paper_size_from_id(&prepared.paper_size);
        let layout = paper_layout(paper);
        let document = PaperDocument::new(&prepared, layout, None);

        let mut body_html = document.paper_html().html().to_owned();
        for (name, pic) in document.pictures() {
            let mime = if pic.format == "jpeg" {
                "image/jpeg"
            } else {
                "image/png"
            };
            let data_uri = format!("data:{mime};base64,{}", encode_base64(&pic.data));
            body_html = body_html.replace(name, &data_uri);
        }

        let inner = body_html
            .strip_prefix("<html><body>")
            .and_then(|s| s.strip_suffix("</body></html>"))
            .unwrap_or(&body_html);
        let style =
            PAPER_STYLE_SHEET.replace("\"MONO\"", "ui-monospace, SFMono-Regular, Menlo, monospace");
        let page_size_css = match paper {
            PaperSize::Letter => "letter",
            PaperSize::A4 => "A4",
        };
        let escaped_title = escape_html_text(document.title());
        let html = format!(
            "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n\
             <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
             <meta name=\"generator\" content=\"Brulion\">\n\
             <title>{escaped_title}</title>\n\
             <style>\n@page {{ size: {page_size_css}; margin: 20mm; }}\n{style}\n</style>\n\
             </head>\n<body>\n{inner}\n</body>\n</html>\n"
        );

        ExportResult {
            files: vec![ExportedFile {
                name: paper_file_name(&prepared, "-paper.html"),
                mime: "text/html; charset=utf-8".to_owned(),
                data: html.into_bytes(),
            }],
            warnings: document.warnings().to_vec(),
        }
    }
}

fn escape_html_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

/// Returns all built-in `brulion-io` exporters plus native PDF (`PaperPdfRenderer`) and the
/// print-ready `paper-html` exporter backed by [`brulion_io::paperdoc::PaperDocument`].
fn all_exporters_with_paper(paper_opts: PaperPdfOptions) -> ExporterRegistry {
    let mut registry = exporters_with_paper(Some(PaperPdfRenderer::shared(paper_opts)));
    registry.register_after(Box::new(PaperHtmlExporter), "pdf");
    registry
}

fn all_exporters() -> ExporterRegistry {
    all_exporters_with_paper(PaperPdfOptions::default())
}

// ---------------------------------------------------------------------------
// Capabilities catalog
// ---------------------------------------------------------------------------

fn importer_accepts_directory(id: &str) -> bool {
    !matches!(id, "evernote" | "simplenote" | "roam" | "ics")
}

fn importer_description(id: &str, name: &str) -> String {
    match id {
        "obsidian" => {
            "Import an Obsidian vault folder or ZIP archive with wikilinks and assets".to_owned()
        }
        "logseq" => "Import a Logseq graph (pages, journals, properties, and assets)".to_owned(),
        "notion" => "Import a Notion Markdown & CSV ZIP export with nested pages".to_owned(),
        "evernote" => "Import Evernote ENEX XML exports with embedded attachments".to_owned(),
        "keep" => "Import Google Keep Takeout JSON notes and media".to_owned(),
        "onenote" => "Import Microsoft OneNote HTML pages and resource bundles".to_owned(),
        "applenotes" => "Import Apple Notes NoteStore.sqlite databases and attachments".to_owned(),
        "mstodo" => "Import Microsoft To Do task lists from JSON bundles".to_owned(),
        "todoist" => "Import Todoist project CSV/JSON templates and tasks".to_owned(),
        "joplin" => "Import Joplin JEX/RAW tar archives or Markdown directories".to_owned(),
        "simplenote" => "Import Simplenote notes.json or ZIP exports".to_owned(),
        "roam" => "Import Roam Research JSON graphs with block references".to_owned(),
        "trilium" => "Import Trilium Notes exports with hierarchy, journals, and canvas".to_owned(),
        "bear" => "Import Bear .bear2bk, .textpack, or Markdown archives".to_owned(),
        "airtable" => "Import Airtable CSV/JSON tables into typed notes and bases".to_owned(),
        "markdown" => "Import plain Markdown or text files, folders, or ZIP archives".to_owned(),
        "html" => "Import HTML documents or web archive folders into Markdown".to_owned(),
        "csv" => "Import CSV/TSV spreadsheets as structured Markdown pages".to_owned(),
        "ics" => "Import iCalendar (.ics) events and reminders".to_owned(),
        _ => format!("Import notes from {name}"),
    }
}

fn exporter_description(id: &str, name: &str) -> String {
    match id {
        "markdown-zip" => "Plain Markdown files and attachments packed in a ZIP archive".to_owned(),
        "obsidian-zip" => {
            "Obsidian-compatible vault ZIP with .obsidian settings and block refs".to_owned()
        }
        "logseq-zip" => "Logseq graph ZIP with pages, journals, UUIDs, and config.edn".to_owned(),
        "html-site" => {
            "Multi-page static HTML website with tag pages and backlinks in a ZIP".to_owned()
        }
        "html-single" => "Single self-contained HTML document with embedded images".to_owned(),
        "pdf" => {
            "Native vector PDF document with A4/Letter/Legal/A5 layout, margins, and optional TOC"
                .to_owned()
        }
        "paper-html" => "Print-ready Paper HTML formatted with A4/Letter page styles".to_owned(),
        "docx" => "Microsoft Word (.docx) document generated from Brulion Paper layout".to_owned(),
        "pandoc" => "Pandoc Markdown bundle with YAML metadata and attachments in a ZIP".to_owned(),
        "json" => "Structured Brulion JSON v1 export of notes, tasks, and metadata".to_owned(),
        "ics" => "iCalendar (.ics) feed of scheduled tasks, reminders, and events".to_owned(),
        "opml" => "OPML outline XML compatible with outliners and mind-mapping apps".to_owned(),
        "tasks-csv" => "Spreadsheet CSV table of all notebook tasks and due dates".to_owned(),
        _ => format!("Export notebook to {name}"),
    }
}

/// Builds the complete native import/export capability list directly from `brulion-io`.
pub fn list_capabilities() -> IoCapabilitiesDto {
    let importers = builtin_registry()
        .importers()
        .iter()
        .map(|imp| {
            let id = imp.id().to_owned();
            let name = imp.name();
            let description = importer_description(&id, &name);
            let accepts_directory = importer_accepts_directory(&id);
            ImporterCapabilityDto {
                id,
                name,
                description,
                extensions: imp.file_types(),
                accepts_directory,
                accepts_file: true,
            }
        })
        .collect();

    let exporters = all_exporters()
        .exporters()
        .iter()
        .map(|exp| {
            let id = exp.id().to_owned();
            let name = exp.name();
            let description = exporter_description(&id, &name);
            ExporterCapabilityDto {
                id,
                name,
                description,
                default_extension: exp.file_extension(),
                produces_directory: false,
            }
        })
        .collect();

    IoCapabilitiesDto {
        importers,
        exporters,
    }
}

// ---------------------------------------------------------------------------
// Path safety, atomic writes, and vault loading helpers
// ---------------------------------------------------------------------------

fn expand_tilde_path(raw: &str) -> Option<String> {
    let rest = if raw == "~" {
        ""
    } else {
        raw.strip_prefix("~/")
            .or_else(|| raw.strip_prefix("~\\"))?
            .trim_start_matches(['/', '\\'])
    };
    let home = std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()))
        .map(PathBuf::from)?;
    let joined = if rest.is_empty() {
        home
    } else {
        home.join(rest)
    };
    joined.to_str().map(str::to_owned)
}

fn validate_external_path(raw: &str, label: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(format!("{label} is required"));
    }
    let expanded = expand_tilde_path(trimmed).unwrap_or_else(|| trimmed.to_owned());
    validate_root(&expanded)
}

fn validate_target_folder(raw: Option<&str>) -> Result<String, String> {
    let Some(input) = raw else {
        return Ok(DEFAULT_IMPORT_TARGET_FOLDER.to_owned());
    };
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let parts = normalize_rel(trimmed)?;
    let joined = parts.join("/");
    if joined.is_empty() {
        return Ok(String::new());
    }
    if vault_paths::is_ignored(&joined) || parts.iter().any(|seg| seg.starts_with('.')) {
        return Err(format!(
            "Target folder cannot point inside a hidden or protected folder: {joined}"
        ));
    }
    Ok(joined)
}

fn paths_overlap(a: &Path, b: &Path) -> bool {
    let canon_a = fs::canonicalize(a).unwrap_or_else(|_| a.to_path_buf());
    let canon_b = fs::canonicalize(b).unwrap_or_else(|_| b.to_path_buf());
    canon_a == canon_b || canon_a.starts_with(&canon_b) || canon_b.starts_with(&canon_a)
}

fn is_archive_extension(path: &str) -> bool {
    matches!(
        vault_paths::extension(path).as_str(),
        ".zip" | ".bear2bk" | ".textpack" | ".jex" | ".tar"
    )
}

fn vault_display_name(vault_root: &Path) -> String {
    vault_root
        .file_name()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Brulion")
        .to_owned()
}

fn ensure_parent_within_canonical(dest_file: &Path, canonical_root: &Path) -> Result<(), String> {
    let parent = dest_file
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| format!("Invalid destination path: {}", dest_file.display()))?;
    fs::create_dir_all(parent).map_err(|e| io_err(&e, &parent.to_string_lossy()))?;
    let canonical_parent =
        fs::canonicalize(parent).map_err(|e| io_err(&e, &parent.to_string_lossy()))?;
    if !canonical_parent.starts_with(canonical_root) {
        return Err(format!(
            "EINVAL: destination escapes root directory: {}",
            dest_file.display()
        ));
    }
    Ok(())
}

fn allocate_temp_file(parent: &Path, tag: &str) -> Result<(PathBuf, File), String> {
    let pid = std::process::id();
    for _ in 0..64 {
        let seq = ATOMIC_WRITE_SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!("{TEMP_PREFIX}{tag}-{pid}-{seq}.tmp"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Ok((candidate, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(io_err(&e, &candidate.to_string_lossy())),
        }
    }
    Err(format!(
        "EEXIST: could not allocate temporary file in {}",
        parent.display()
    ))
}

fn write_bytes_atomic(dest: &Path, data: &[u8]) -> Result<(), String> {
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| format!("Invalid file path: {}", dest.display()))?;
    fs::create_dir_all(parent).map_err(|e| io_err(&e, &parent.to_string_lossy()))?;

    let (tmp_path, mut file) = allocate_temp_file(parent, "io")?;
    let write_res = file.write_all(data).and_then(|()| file.sync_all());
    drop(file);
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(io_err(&e, &tmp_path.to_string_lossy()));
    }
    if let Err(e) = fs::rename(&tmp_path, dest) {
        let _ = fs::remove_file(&tmp_path);
        return Err(io_err(&e, &dest.to_string_lossy()));
    }
    Ok(())
}

fn copy_file_atomic(src: &Path, dest: &Path) -> Result<u64, String> {
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| format!("Invalid file path: {}", dest.display()))?;
    fs::create_dir_all(parent).map_err(|e| io_err(&e, &parent.to_string_lossy()))?;

    let mut reader = File::open(src).map_err(|e| io_err(&e, &src.to_string_lossy()))?;
    let (tmp_path, mut writer) = allocate_temp_file(parent, "copy")?;
    let copied = io::copy(&mut reader, &mut writer).and_then(|bytes| {
        writer.sync_all()?;
        Ok(bytes)
    });
    drop(writer);
    let bytes = match copied {
        Ok(n) => n,
        Err(e) => {
            let _ = fs::remove_file(&tmp_path);
            return Err(io_err(&e, &tmp_path.to_string_lossy()));
        }
    };
    if let Err(e) = fs::rename(&tmp_path, dest) {
        let _ = fs::remove_file(&tmp_path);
        return Err(io_err(&e, &dest.to_string_lossy()));
    }
    Ok(bytes)
}

fn next_non_colliding_path(vault_root_norm: &str, rel: &str) -> Result<(PathBuf, String), String> {
    let resolved = resolve_entry(vault_root_norm, rel)?;
    if !resolved.abs.exists() {
        return Ok((resolved.abs, resolved.rel));
    }

    let (dir, base) = match resolved.rel.rsplit_once('/') {
        Some((d, b)) => (Some(d), b),
        None => (None, resolved.rel.as_str()),
    };
    let (stem, ext) = match base.rfind('.') {
        Some(dot) if dot > 0 => (&base[..dot], &base[dot..]),
        _ => (base, ""),
    };

    for suffix in 2..10_000 {
        let candidate_name = format!("{stem} {suffix}{ext}");
        let candidate_rel = match dir {
            Some(d) => format!("{d}/{candidate_name}"),
            None => candidate_name,
        };
        let candidate = resolve_entry(vault_root_norm, &candidate_rel)?;
        if !candidate.abs.exists() {
            return Ok((candidate.abs, candidate.rel));
        }
    }
    Err(format!(
        "EEXIST: could not allocate unique filename for {}",
        resolved.rel
    ))
}

fn open_native_vault(vault_root: &str) -> Result<(Vault, PathBuf, String), String> {
    let root_path = validate_root(vault_root)?;
    let root_norm = normalize_root_str(&root_path.to_string_lossy());
    let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
    let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
    let mut vault = Vault::new(&root_norm, "", fs, clock);
    vault
        .open()
        .map_err(|e| format!("Cannot open active vault: {e}"))?;
    Ok((vault, root_path, root_norm))
}

// ---------------------------------------------------------------------------
// Blocking workers (pure filesystem + domain crate logic; unit-testable)
// ---------------------------------------------------------------------------

fn collect_import_inputs(
    source_path: &Path,
    warnings: &mut Vec<String>,
) -> Result<(Vec<InputFile>, usize), String> {
    if !source_path.exists() {
        return Err(format!(
            "Source path does not exist: {}",
            source_path.display()
        ));
    }

    let mut inputs: Vec<InputFile> = Vec::new();
    let mut skipped = 0usize;

    if source_path.is_file() {
        let file_name = source_path
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("Invalid source file name: {}", source_path.display()))?;
        let meta =
            fs::metadata(source_path).map_err(|e| io_err(&e, &source_path.to_string_lossy()))?;
        let size = meta.len();
        let abs_str = source_path.to_string_lossy().into_owned();
        if is_archive_extension(file_name)
            || (size > STAGED_MEDIA_THRESHOLD_BYTES && is_staged_kind(file_name))
        {
            inputs.push(InputFile::on_disk_file(
                file_name,
                abs_str,
                i64::try_from(size).unwrap_or(i64::MAX),
            ));
        } else if size > MAX_IN_MEMORY_IMPORT_BYTES {
            return Err(format!(
                "Source file exceeds maximum size limit ({} MB): {file_name}",
                MAX_IN_MEMORY_IMPORT_BYTES / (1024 * 1024)
            ));
        } else {
            let bytes =
                fs::read(source_path).map_err(|e| io_err(&e, &source_path.to_string_lossy()))?;
            inputs.push(InputFile::new(file_name, bytes));
        }
        return Ok((inputs, skipped));
    }

    if !source_path.is_dir() {
        return Err(format!(
            "Source path is neither a regular file nor a directory: {}",
            source_path.display()
        ));
    }

    let walker = WalkDir::new(source_path)
        .follow_links(false)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|entry| {
            if entry.depth() == 0 {
                return true;
            }
            let name = entry.file_name().to_string_lossy();
            !SKIPPED_DIRS.contains(&name.as_ref()) && name != "__MACOSX"
        });

    for entry_res in walker {
        let entry = match entry_res {
            Ok(e) => e,
            Err(err) => {
                skipped += 1;
                warnings.push(format!("Skipped unreadable entry: {err}"));
                continue;
            }
        };
        let file_type = entry.file_type();
        if file_type.is_dir() {
            continue;
        }
        if !file_type.is_file() {
            skipped += 1;
            continue;
        }
        let Some(rel) = rel_from_abs(source_path, entry.path()) else {
            skipped += 1;
            continue;
        };
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(err) => {
                skipped += 1;
                warnings.push(format!("Skipped {rel}: {err}"));
                continue;
            }
        };
        let size = meta.len();
        let abs_str = entry.path().to_string_lossy().into_owned();
        if is_archive_extension(&rel)
            || (size > STAGED_MEDIA_THRESHOLD_BYTES && is_staged_kind(&rel))
        {
            inputs.push(InputFile::on_disk_file(
                rel,
                abs_str,
                i64::try_from(size).unwrap_or(i64::MAX),
            ));
            continue;
        }
        if size > MAX_IN_MEMORY_IMPORT_BYTES {
            skipped += 1;
            warnings.push(format!(
                "Skipped {rel}: file exceeds {} MB limit",
                MAX_IN_MEMORY_IMPORT_BYTES / (1024 * 1024)
            ));
            continue;
        }
        match fs::read(entry.path()) {
            Ok(bytes) => inputs.push(InputFile::new(rel, bytes)),
            Err(err) => {
                skipped += 1;
                warnings.push(format!("Skipped {rel}: {err}"));
            }
        }
    }

    Ok((inputs, skipped))
}

/// Shared core importing pre-collected [`InputFile`]s (from disk or cloud downloads) into
/// `vault_root`, supporting dry-run preview (`dry_run: true`) and custom CSV mapping options.
pub(crate) fn import_entries_into_vault_blocking(
    vault_root: &str,
    importer_id: &str,
    inputs: &[InputFile],
    target_folder_raw: Option<&str>,
    dry_run: bool,
    csv_options: Option<&CsvImportOptionsDto>,
) -> Result<ImportRunResult, String> {
    let importer_id = importer_id.trim();
    if importer_id.is_empty() {
        return Err("Importer ID is required".to_owned());
    }
    let registry = builtin_registry();
    let importer = registry
        .by_id(importer_id)
        .ok_or_else(|| format!("Unknown importer: {importer_id}"))?;
    if inputs.is_empty() {
        return Err("No importable files provided".to_owned());
    }

    let target_folder = validate_target_folder(target_folder_raw)?;
    let (mut vault, vault_path, vault_root_norm) = open_native_vault(vault_root)?;
    let canonical_vault =
        fs::canonicalize(&vault_path).map_err(|e| io_err(&e, &vault_path.to_string_lossy()))?;

    let existing_keys: HashSet<String> = vault
        .files()
        .into_iter()
        .map(|stat| path_key(&stat.path))
        .collect();
    let vault_root_for_exists = vault_root_norm.clone();
    let exists_fn: ExistsFn = Rc::new(move |rel: &str| {
        if existing_keys.contains(&path_key(rel)) {
            return true;
        }
        resolve_entry(&vault_root_for_exists, rel).is_ok_and(|resolved| resolved.abs.exists())
    });

    let now = TimeZone::system().to_datetime(Timestamp::now());
    let mut options = ImportOptions {
        target_folder: target_folder.clone(),
        config: vault.config().clone(),
        attachment_subfolder: String::new(),
        time_zone: TimeZone::system(),
        exists: Some(exists_fn),
        now: Some(now),
        ..ImportOptions::default()
    };
    if let Some(csv_dto) = csv_options {
        options.csv = dto_to_csv_options(csv_dto);
    }

    let import_res = run_import(importer, inputs, &options);
    let mut warnings = import_res.warnings;

    let mut imported_pages = 0usize;
    let mut imported_assets = 0usize;
    let mut imported_config_files = 0usize;
    let mut skipped = 0usize;
    let mut sample_paths: Vec<String> = Vec::new();

    let mut encrypted_days = EncryptedDays::new(&vault);
    for file in import_res.files {
        let resolved = match resolve_entry(&vault_root_norm, &file.path) {
            Ok(r) => r,
            Err(err) => {
                skipped += 1;
                warnings.push(format!("Skipped unsafe path '{}': {err}", file.path));
                continue;
            }
        };
        if vault_paths::is_ignored(&resolved.rel) {
            skipped += 1;
            warnings.push(format!("Skipped protected vault path '{}'", resolved.rel));
            continue;
        }

        // Nothing plain goes beside a day's encrypted page, and an importer has no key to that.
        if let Some(day) = encrypted_days.at(&mut vault, &resolved.rel) {
            skipped += 1;
            warnings.push(format!("Cannot write {}: {day}", resolved.rel));
            continue;
        }

        let (final_abs, final_rel) = if file.append {
            (resolved.abs, resolved.rel)
        } else {
            next_non_colliding_path(&vault_root_norm, &resolved.rel)?
        };

        if sample_paths.len() < MAX_PREVIEW_SAMPLE_PATHS {
            sample_paths.push(final_rel.clone());
        }

        if !dry_run {
            ensure_parent_within_canonical(&final_abs, &canonical_vault)?;
            if file.append && final_abs.is_file() {
                let existing =
                    fs::read(&final_abs).map_err(|e| io_err(&e, &final_abs.to_string_lossy()))?;
                let merged = append_imported(&existing, &file.data);
                write_bytes_atomic(&final_abs, &merged)?;
            } else if !file.file.is_empty() {
                copy_file_atomic(Path::new(&file.file), &final_abs)?;
            } else {
                write_bytes_atomic(&final_abs, &file.data)?;
            }
        }

        if vault_paths::is_markdown(&final_rel) {
            imported_pages += 1;
        } else {
            imported_assets += 1;
        }
    }

    for cfg in import_res.config_files {
        if !is_allowed_config_import_path(&cfg.path) {
            skipped += 1;
            warnings.push(format!(
                "Skipped non-allowlisted config path '{}'",
                cfg.path
            ));
            continue;
        }
        let resolved = match resolve_entry(&vault_root_norm, &cfg.path) {
            Ok(r) => r,
            Err(err) => {
                skipped += 1;
                warnings.push(format!("Skipped unsafe config path '{}': {err}", cfg.path));
                continue;
            }
        };
        if !dry_run {
            ensure_parent_within_canonical(&resolved.abs, &canonical_vault)?;
            write_bytes_atomic(&resolved.abs, &cfg.data)?;
        }
        imported_config_files += 1;
    }

    Ok(ImportRunResult {
        importer_id: importer_id.to_owned(),
        dry_run,
        imported_pages,
        imported_assets,
        imported_config_files,
        skipped,
        sample_paths,
        warnings,
        target_folder,
    })
}

/// Runs a real `brulion-io` import from `request.source_path` into `vault_root` (or dry-run preview
/// when `request.dry_run` is true).
pub fn import_into_vault_blocking(
    vault_root: &str,
    request: &ImportRunRequest,
) -> Result<ImportRunResult, String> {
    let source_path = validate_external_path(&request.source_path, "Source path")?;
    let mut collect_warnings: Vec<String> = Vec::new();
    let (inputs, collect_skipped) = collect_import_inputs(&source_path, &mut collect_warnings)?;
    if inputs.is_empty() {
        return Err(format!(
            "No importable files found at {}",
            source_path.display()
        ));
    }
    let mut res = import_entries_into_vault_blocking(
        vault_root,
        &request.importer_id,
        &inputs,
        request.target_folder.as_deref(),
        request.dry_run,
        request.csv_options.as_ref(),
    )?;
    res.skipped += collect_skipped;
    if !collect_warnings.is_empty() {
        collect_warnings.extend(res.warnings);
        res.warnings = collect_warnings;
    }
    Ok(res)
}

/// Analyzes a CSV/TSV file or folder on disk for column mapping, type inference, and row preview.
pub fn analyze_csv_file_blocking(
    request: &AnalyzeCsvFileRequest,
) -> Result<IoCsvAnalysisResult, String> {
    let source_path = validate_external_path(&request.source_path, "Source path")?;
    let mut warnings = Vec::new();
    let (inputs, _) = collect_import_inputs(&source_path, &mut warnings)?;
    if inputs.is_empty() {
        return Err(format!(
            "No readable CSV files found at {}",
            source_path.display()
        ));
    }
    let tz = TimeZone::system();
    let mut res = analyze_csv_input_files(
        &inputs,
        request.flavor.as_deref(),
        request.options.as_ref(),
        &tz,
    );
    if !warnings.is_empty() {
        warnings.extend(res.warnings);
        res.warnings = warnings;
    }
    Ok(res)
}

/// Runs a real `brulion-io` export from `vault_root` to `request.destination_path`.
pub fn export_vault_blocking(
    vault_root: &str,
    request: &ExportRunRequest,
) -> Result<ExportRunResult, String> {
    let exporter_id = request.exporter_id.trim();
    if exporter_id.is_empty() {
        return Err("Exporter ID is required".to_owned());
    }
    let paper_opts = PaperPdfOptions {
        margin_mm: request.margin_mm.map(f64::from),
        include_toc: request.include_toc.unwrap_or(false),
        page_numbers: request.page_numbers.unwrap_or(true),
    };
    let registry = all_exporters_with_paper(paper_opts);
    let exporter = registry
        .by_id(exporter_id)
        .ok_or_else(|| format!("Unknown exporter: {exporter_id}"))?;

    let dest_path = validate_external_path(&request.destination_path, "Destination path")?;
    let (mut vault, vault_path, _vault_root_norm) = open_native_vault(vault_root)?;
    let config = vault.config().clone();
    let vault_name = vault_display_name(&vault_path);

    let requested_pages: Vec<String> = request
        .page_ids
        .iter()
        .map(|id| vault_paths::normalize(id.trim()))
        .filter(|id| !id.is_empty())
        .collect();

    let mut entries: Vec<FileEntry> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();

    if let Some(cfg_bytes) = vault.read_binary(".brulion/config.json") {
        entries.push(FileEntry::new(".brulion/config.json", cfg_bytes));
    }
    for meta_path in [
        ".brulion/types.json",
        ".brulion/bookmarks.json",
        ".brulion/graph.json",
        ".brulion/hotkeys.json",
        ".brulion/workspaces.json",
        ".brulion/unique-note.json",
        ".brulion/appearance.json",
    ] {
        if let Some(bytes) = vault.read_binary(meta_path) {
            entries.push(FileEntry::new(meta_path, bytes));
        }
    }
    let snippets_dir = vault_path.join(".brulion").join("snippets");
    if snippets_dir.is_dir()
        && let Ok(read_dir) = fs::read_dir(&snippets_dir)
    {
        for entry in read_dir.flatten() {
            let path = entry.path();
            if path.is_file()
                && let Some(name) = path.file_name().and_then(|n| n.to_str())
                && name.to_ascii_lowercase().ends_with(".css")
                && let Ok(bytes) = fs::read(&path)
            {
                entries.push(FileEntry::new(format!(".brulion/snippets/{name}"), bytes));
            }
        }
    }

    let all_files = vault.files();
    if requested_pages.is_empty() {
        for stat in all_files {
            if vault_paths::is_ignored(&stat.path) || vault_paths::is_conflict_copy(&stat.path) {
                continue;
            }
            match vault.read_binary(&stat.path) {
                Some(bytes) => entries.push(FileEntry::new(stat.path, bytes)),
                None => warnings.push(format!("Could not read vault file: {}", stat.path)),
            }
        }
    } else {
        let mut index = VaultIndex::new(dialect_config(&config));
        index.begin_batch(Links::Now);
        for stat in &all_files {
            if vault_paths::is_ignored(&stat.path) || vault_paths::is_conflict_copy(&stat.path) {
                continue;
            }
            if reads_text(&stat.path) {
                let text = vault.read_text(&stat.path).unwrap_or_default();
                index.update(&stat.path, &text);
            } else {
                index.update(&stat.path, "");
            }
        }
        index.end_batch(Links::Now);

        let mut selected_paths: HashSet<String> = HashSet::new();
        let mut matched_pages = 0usize;
        for page_path in &requested_pages {
            if index.contains(page_path) {
                selected_paths.insert(page_path.clone());
                matched_pages += 1;
                for link in index.outgoing_links(page_path) {
                    if let Some(target) = link.target.as_deref()
                        && index.contains(target)
                        && index.note(target).is_none()
                    {
                        selected_paths.insert(target.to_owned());
                    }
                }
            } else {
                warnings.push(format!("Requested page not found: {page_path}"));
            }
        }
        if matched_pages == 0 {
            return Err(format!(
                "No matching pages found in vault: {}",
                requested_pages.join(", ")
            ));
        }

        let mut sorted: Vec<String> = selected_paths.into_iter().collect();
        sorted.sort();
        for path in sorted {
            match vault.read_binary(&path) {
                Some(bytes) => entries.push(FileEntry::new(path, bytes)),
                None => warnings.push(format!("Could not read vault file: {path}")),
            }
        }
    }

    let now = TimeZone::system().to_datetime(Timestamp::now());
    let export_input = ExportInput {
        files: entries,
        config,
        vault_name,
        now: Some(now),
        paper_size: request
            .paper_size
            .as_deref()
            .unwrap_or("a4")
            .to_ascii_lowercase(),
        ..ExportInput::default()
    };

    let mut export_res = run_export(exporter, &export_input);
    warnings.extend(export_res.warnings);

    // Optional BRL1 password protection for single-file HTML exports.
    if exporter_id == "html-single"
        && let Some(password) = request.password.as_deref().filter(|p| !p.is_empty())
        && let Some(first) = export_res.files.first_mut()
    {
        let mut texts = lock_texts();
        if let Some(hint) = request
            .password_hint
            .as_deref()
            .map(str::trim)
            .filter(|h| !h.is_empty())
        {
            texts.prompt = format!("{} ({hint})", texts.prompt);
        }
        let protection = SiteProtection {
            password: password.to_owned(),
            salt: Vec::new(),
            iterations: PROTECT_ITERATIONS,
            random: None,
        };
        let sealed = protect_site(
            &[FileEntry::new(
                "index.html",
                std::mem::take(&mut first.data),
            )],
            &protection,
            &texts,
        );
        if !sealed.error_code.is_empty() {
            return Err(format!(
                "Failed to password-protect HTML: {}",
                sealed.error_code
            ));
        }
        first.data = sealed
            .files
            .into_iter()
            .find(|f| f.path == "index.html")
            .map(|f| f.data)
            .ok_or_else(|| "Missing protected index.html output".to_owned())?;
    }

    let default_ext = exporter.file_extension();
    let dest_str = dest_path.to_string_lossy();
    let is_explicit_file = !dest_path.is_dir()
        && export_res.files.len() == 1
        && !default_ext.is_empty()
        && dest_str
            .to_ascii_lowercase()
            .ends_with(&default_ext.to_ascii_lowercase());

    let (files_written, total_bytes, output_path) = if is_explicit_file {
        let exported = &export_res.files[0];
        let parent = dest_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .ok_or_else(|| format!("Invalid destination path: {}", dest_path.display()))?;
        fs::create_dir_all(parent).map_err(|e| io_err(&e, &parent.to_string_lossy()))?;
        write_bytes_atomic(&dest_path, &exported.data)?;
        (
            1,
            exported.data.len() as u64,
            normalize_root_str(&dest_path.to_string_lossy()),
        )
    } else {
        if dest_path.is_file() {
            return Err(format!(
                "Destination path is an existing file; choose a folder or a '{default_ext}' file path"
            ));
        }
        fs::create_dir_all(&dest_path).map_err(|e| io_err(&e, &dest_path.to_string_lossy()))?;
        let canonical_dest =
            fs::canonicalize(&dest_path).map_err(|e| io_err(&e, &dest_path.to_string_lossy()))?;
        let dest_norm = normalize_root_str(&dest_path.to_string_lossy());

        let mut written_count = 0usize;
        let mut written_bytes = 0u64;
        let mut written_paths: Vec<PathBuf> = Vec::new();
        for exported in &export_res.files {
            let safe_rel = match normalize_rel(&exported.name) {
                Ok(parts) if !parts.is_empty() => parts.join("/"),
                _ => {
                    let fallback = vault_paths::sanitize_file_name(&exported.name);
                    if fallback.is_empty() {
                        format!("export{default_ext}")
                    } else {
                        fallback
                    }
                }
            };
            let resolved = resolve_entry(&dest_norm, &safe_rel)?;
            ensure_parent_within_canonical(&resolved.abs, &canonical_dest)?;
            write_bytes_atomic(&resolved.abs, &exported.data)?;
            written_count += 1;
            written_bytes = written_bytes.saturating_add(exported.data.len() as u64);
            written_paths.push(resolved.abs);
        }

        let resolved_out = if written_paths.len() == 1 {
            normalize_root_str(&written_paths[0].to_string_lossy())
        } else {
            dest_norm
        };
        (written_count, written_bytes, resolved_out)
    };

    Ok(ExportRunResult {
        exporter_id: exporter_id.to_owned(),
        files_written,
        total_bytes,
        output_path,
        warnings,
    })
}

struct PreparedPublish {
    site_input: SiteInput,
    excluded_paths: HashSet<String>,
    now: jiff::civil::DateTime,
}

fn prepare_publish_input(
    vault_root: &str,
    scope_kind: PublishScopeKind,
    page_id: Option<&str>,
    tag: Option<&str>,
    site_title: &str,
    include_attachments: bool,
) -> Result<PreparedPublish, String> {
    let mut publish_scope = PublishScope::default();
    match scope_kind {
        PublishScopeKind::Vault => {
            publish_scope.add(PublishItem::new(ItemKind::Notebook, ""));
        }
        PublishScopeKind::Page => {
            let raw_page = page_id
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "pageId is required when publish scope is 'page'".to_owned())?;
            publish_scope.add(PublishItem::new(ItemKind::Page, raw_page));
        }
        PublishScopeKind::Tag => {
            let raw_tag = tag
                .map(str::trim)
                .map(|s| s.trim_start_matches('#'))
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "tag is required when publish scope is 'tag'".to_owned())?;
            publish_scope.add(PublishItem::new(ItemKind::Tag, raw_tag));
        }
    }

    let (mut vault, vault_path, _vault_root_norm) = open_native_vault(vault_root)?;
    let config = vault.config().clone();
    let all_files = vault.files();

    let mut excluded_paths: HashSet<String> = HashSet::new();
    let mut index = VaultIndex::new(dialect_config(&config));
    index.begin_batch(Links::Now);
    for stat in &all_files {
        if is_encrypted_file(&stat.path) {
            excluded_paths.insert(stat.path.clone());
        }
        if vault_paths::is_ignored(&stat.path) || vault_paths::is_conflict_copy(&stat.path) {
            continue;
        }
        if reads_text(&stat.path) {
            let text = vault
                .read_text(&stat.path)
                .or_else(|| vault.read_binary(&stat.path).map(|b| from_utf8(&b)))
                .unwrap_or_default();
            index.update(&stat.path, &text);
        } else {
            index.update(&stat.path, "");
        }
    }
    index.end_batch(Links::Now);

    let mut selection = select_files(&index, &config, &publish_scope);
    if !include_attachments {
        selection.attachments.clear();
    }
    for left in &selection.left_out {
        excluded_paths.insert(left.path.clone());
    }

    let mut files: Vec<FileEntry> = Vec::new();
    for path in files_to_read(&selection) {
        if path != ".brulion/config.json"
            && (is_hidden_path(&path)
                || is_encrypted_file(&path)
                || vault_paths::is_conflict_copy(&path))
        {
            excluded_paths.insert(path);
            continue;
        }
        if let Some(bytes) = vault.read_binary(&path) {
            files.push(FileEntry::new(path, bytes));
        }
    }

    let title = if site_title.trim().is_empty() {
        vault_display_name(&vault_path)
    } else {
        site_title.trim().to_owned()
    };
    let now = TimeZone::system().to_datetime(Timestamp::now());
    let site_input = SiteInput {
        files,
        config,
        title,
        now: Some(now),
        content: SiteContent::Site,
        ..SiteInput::default()
    };

    Ok(PreparedPublish {
        site_input,
        excluded_paths,
        now,
    })
}

/// Computes a dry-run static site build preview via `brulion_publish::selection` and `build_site`.
pub fn publish_preview_blocking(
    vault_root: &str,
    request: &PublishRequest,
) -> Result<PublishPreviewResult, String> {
    let mut prepared = prepare_publish_input(
        vault_root,
        request.scope,
        request.page_id.as_deref(),
        request.tag.as_deref(),
        &request.site_title,
        request.include_attachments,
    )?;

    let build = build_site(&prepared.site_input);
    for enc in &build.encrypted_pages {
        prepared.excluded_paths.insert(enc.clone());
    }

    let sample_paths = build
        .files
        .iter()
        .take(MAX_PREVIEW_SAMPLE_PATHS)
        .map(|f| f.path.clone())
        .collect();

    Ok(PublishPreviewResult {
        page_count: build.pages,
        asset_count: build.attachments,
        total_bytes: u64::try_from(build.bytes).unwrap_or(0),
        excluded_count: prepared.excluded_paths.len(),
        sample_paths,
    })
}

fn build_protected_entries_with_hint(
    site_input: &SiteInput,
    password: &str,
    password_hint: Option<&str>,
    salt: &[u8],
    excluded_paths: &mut HashSet<String>,
) -> Result<Vec<FileEntry>, String> {
    let mut export = ExportInput {
        config: site_input.config.clone(),
        vault_name: site_input.title.clone(),
        now: site_input.now,
        footer: if site_input.footer.is_empty() {
            published_footer()
        } else {
            site_input.footer.clone()
        },
        calc_locale: site_input.calc_locale,
        ..ExportInput::default()
    };

    for file in &site_input.files {
        if file.path == ".brulion/config.json" {
            export.files.push(file.clone());
            continue;
        }
        if is_hidden_path(&file.path)
            || is_encrypted_file(&file.path)
            || vault_paths::is_conflict_copy(&file.path)
        {
            excluded_paths.insert(file.path.clone());
            continue;
        }
        if !vault_paths::is_markdown(&file.path) {
            export.files.push(file.clone());
            continue;
        }
        let stripped = strip_encrypted(&from_utf8(&file.data));
        if stripped.whole_page {
            excluded_paths.insert(file.path.clone());
            continue;
        }
        if stripped.removed > 0 {
            export.files.push(FileEntry::new(
                file.path.clone(),
                stripped.text.into_bytes(),
            ));
        } else {
            export.files.push(file.clone());
        }
    }

    // Never include plaintext search index in a password-protected site.
    let plain_entries = html_site_files(&export, &HtmlSiteOptions { search: false });
    let mut texts = lock_texts();
    if let Some(hint) = password_hint.map(str::trim).filter(|h| !h.is_empty()) {
        texts.prompt = format!("{} ({hint})", texts.prompt);
    }

    let protection = SiteProtection {
        password: password.to_owned(),
        salt: salt.to_vec(),
        iterations: PROTECT_ITERATIONS,
        random: None,
    };
    let protected = protect_site(&plain_entries, &protection, &texts);
    if !protected.error_code.is_empty() {
        return Err(format!(
            "Failed to password-protect site: {}",
            protected.error_code
        ));
    }
    Ok(protected.files)
}

fn build_site_with_protection(
    prepared: &mut PreparedPublish,
    password: Option<&str>,
    password_hint: Option<&str>,
    salt: &[u8],
) -> Result<SiteBuild, String> {
    let mut build = if let Some(pw) = password {
        let hint = password_hint.map(str::trim).filter(|h| !h.is_empty());
        if hint.is_some() {
            let entries = build_protected_entries_with_hint(
                &prepared.site_input,
                pw,
                hint,
                salt,
                &mut prepared.excluded_paths,
            )?;
            let mut sb = SiteBuild::default();
            for entry in entries {
                let sha = sha256_hex(&entry.data);
                let gsha = blob_sha(&entry.data);
                let len = i64::try_from(entry.data.len()).unwrap_or(i64::MAX);
                sb.bytes += len;
                sb.files.push(brulion_publish::site::SiteFile {
                    path: entry.path,
                    data: entry.data,
                    sha256: sha,
                    git_sha: gsha,
                });
            }
            sb
        } else {
            let mut protected_input = prepared.site_input.clone();
            protected_input.protect = true;
            protected_input.protection = SiteProtection {
                password: pw.to_owned(),
                salt: salt.to_vec(),
                iterations: PROTECT_ITERATIONS,
                random: None,
            };
            let sb = build_site(&protected_input);
            if !sb.error_code.is_empty() {
                return Err(format!(
                    "Failed to password-protect site: {}",
                    sb.error_code
                ));
            }
            sb
        }
    } else {
        build_site(&prepared.site_input)
    };

    for enc in &build.encrypted_pages {
        prepared.excluded_paths.insert(enc.clone());
    }
    for file in &mut build.files {
        if file.sha256.is_empty() {
            file.sha256 = sha256_hex(&file.data);
        }
    }
    Ok(build)
}

/// Is `path` (from a previous folder manifest) safe to delete below the destination: relative,
/// "/"-separated, no empty, "." or ".." segment, no hidden segment, no drive or stream (":"), no
/// "\\", no NUL byte? (The same rule as `brulion_publish::backend_folder`.)
fn is_safe_published_relative(path: &str) -> bool {
    if path.is_empty() || path.starts_with('/') || path.contains(['\\', ':', '\0']) {
        return false;
    }
    path.split('/')
        .all(|s| !(s.is_empty() || s == "." || s == ".." || s.starts_with('.')))
}

/// Is every segment of `relative` below `root` a real folder (the last one a regular file), with
/// no symbolic link anywhere on the way? `false` also when something is missing.
fn published_file_without_links(root: &Path, relative: &str) -> bool {
    let segments: Vec<&str> = relative.split('/').collect();
    let mut at = root.to_path_buf();
    for (i, segment) in segments.iter().enumerate() {
        at.push(segment);
        let Ok(meta) = fs::symlink_metadata(&at) else {
            return false;
        };
        let kind = meta.file_type();
        if kind.is_symlink() {
            return false;
        }
        let last = i + 1 == segments.len();
        if (last && !kind.is_file()) || (!last && !kind.is_dir()) {
            return false;
        }
    }
    true
}

/// The manifest and optional `protectSalt` a previous publish left in `canonical_dest`; empty
/// when there is none, when it is not a regular file (a symbolic link is never followed) or when
/// it cannot be read or parsed — then nothing is removed.
fn read_previous_folder_manifest_with_salt(canonical_dest: &Path) -> (PublishManifest, String) {
    let path = canonical_dest.join(PUBLISH_MANIFEST_FILE);
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.file_type().is_file() => {}
        _ => return (PublishManifest::default(), String::new()),
    }
    let Ok(bytes) = fs::read(&path) else {
        return (PublishManifest::default(), String::new());
    };
    match parse_qt_json(&bytes) {
        Ok(value) => (
            manifest_from_json(&value),
            value.get("protectSalt").to_qstring().trim().to_owned(),
        ),
        Err(_) => (PublishManifest::default(), String::new()),
    }
}

#[cfg(test)]
fn read_previous_folder_manifest(canonical_dest: &Path) -> PublishManifest {
    read_previous_folder_manifest_with_salt(canonical_dest).0
}

/// Removes the files `previous` listed that `current` no longer does, then every folder that
/// removal left empty (never `canonical_dest` itself). Unsafe paths and paths through a symbolic
/// link are skipped: nothing outside the folder is ever touched. Returns the paths that could not
/// be removed.
fn remove_stale_published_files(
    canonical_dest: &Path,
    previous: &PublishManifest,
    current: &PublishManifest,
) -> Vec<(String, String)> {
    // (On a case-insensitive file system "A.html" and "a.html" are one file: keep it.)
    let current_folded: HashSet<String> = current.files.keys().map(|k| k.to_lowercase()).collect();
    let mut failed = Vec::new();
    for relative in previous.files.keys() {
        if current.files.contains_key(relative)
            || current_folded.contains(&relative.to_lowercase())
            || !is_safe_published_relative(relative)
            || !published_file_without_links(canonical_dest, relative)
        {
            continue;
        }
        let abs = canonical_dest.join(relative);
        if let Err(e) = fs::remove_file(&abs) {
            if e.kind() != io::ErrorKind::NotFound {
                failed.push((relative.clone(), io_err(&e, &abs.to_string_lossy())));
            }
            continue;
        }
        let mut dir = abs.parent().map(Path::to_path_buf);
        while let Some(at) = dir {
            if at == canonical_dest || !at.starts_with(canonical_dest) {
                break;
            }
            // (Only an empty folder goes; a non-empty one ends the climb.)
            if fs::remove_dir(&at).is_err() {
                break;
            }
            dir = at.parent().map(Path::to_path_buf);
        }
    }
    failed
}

fn write_folder_manifest(
    dest_norm: &str,
    canonical_dest: &Path,
    manifest: &PublishManifest,
    protect_salt: Option<&str>,
) -> Result<(), String> {
    let manifest_resolved = resolve_entry(dest_norm, PUBLISH_MANIFEST_FILE)?;
    ensure_parent_within_canonical(&manifest_resolved.abs, canonical_dest)?;
    let mut manifest_obj = manifest_to_json(manifest);
    if let Some(salt) = protect_salt.filter(|s| !s.is_empty()) {
        manifest_obj.insert("protectSalt", salt);
    }
    let manifest_json = to_json(&QtJsonValue::Object(manifest_obj), JsonFormat::Indented);
    write_bytes_atomic(&manifest_resolved.abs, manifest_json.as_bytes())
}

/// Builds and writes a static HTML site (optionally password-protected with PBKDF2-HMAC-SHA256
/// 600,000 iterations + AES-256-GCM `BRL1`) plus its manifest to `request.destination_dir`.
pub fn publish_to_folder_blocking(
    vault_root: &str,
    request: &PublishFolderRequest,
) -> Result<PublishFolderResult, String> {
    let vault_path = validate_root(vault_root)?;
    let dest_path = validate_external_path(&request.destination_dir, "Destination directory")?;
    if paths_overlap(&vault_path, &dest_path) {
        return Err(
            "Publish destination cannot be the same as, inside, or an ancestor of the active vault"
                .to_owned(),
        );
    }
    if dest_path.is_file() {
        return Err(format!(
            "Destination path is an existing file, expected a directory: {}",
            dest_path.display()
        ));
    }

    let mut prepared = prepare_publish_input(
        vault_root,
        request.scope,
        request.page_id.as_deref(),
        request.tag.as_deref(),
        &request.site_title,
        request.include_attachments,
    )?;

    let password = request.password.as_deref().filter(|p| !p.is_empty());
    let is_protected = password.is_some();

    let dest_norm = normalize_root_str(&dest_path.to_string_lossy());
    let existing_salt = if is_protected && dest_path.is_dir() {
        fs::canonicalize(&dest_path)
            .ok()
            .map(|canon| read_previous_folder_manifest_with_salt(&canon).1)
            .unwrap_or_default()
    } else {
        String::new()
    };
    let mut folder_target = PublishTarget {
        kind: TargetKind::Folder,
        path: dest_norm.clone(),
        protect: is_protected,
        protect_salt: existing_salt,
        ..PublishTarget::default()
    };
    ensure_protect_salt(&mut folder_target);
    let protect_salt = if is_protected {
        decode_base64(&folder_target.protect_salt, Base64Mode::Strict)
            .ok_or_else(|| "Invalid folder publish protection salt".to_owned())?
    } else {
        Vec::new()
    };

    let build = build_site_with_protection(
        &mut prepared,
        password,
        request.password_hint.as_deref(),
        &protect_salt,
    )?;
    let output_entries: Vec<(String, Vec<u8>, String)> = build
        .files
        .into_iter()
        .map(|f| (f.path, f.data, f.sha256))
        .collect();

    fs::create_dir_all(&dest_path).map_err(|e| io_err(&e, &dest_path.to_string_lossy()))?;
    let canonical_dest =
        fs::canonicalize(&dest_path).map_err(|e| io_err(&e, &dest_path.to_string_lossy()))?;
    let (previous_manifest, previous_salt) =
        read_previous_folder_manifest_with_salt(&canonical_dest);

    let mut manifest = PublishManifest {
        identity: identity(&folder_target),
        published_at: Some(local_time(prepared.now)),
        url: format!("{dest_norm}/index.html"),
        ..PublishManifest::default()
    };

    let mut files_written = 0usize;
    let mut total_bytes = 0u64;
    let mut seen: HashSet<String> = HashSet::new();
    let mut write_error: Option<String> = None;

    for (rel_path, data, sha256) in output_entries {
        let resolved = match resolve_entry(&dest_norm, &rel_path) {
            Ok(r) => r,
            Err(e) => {
                write_error = Some(e);
                break;
            }
        };
        if !seen.insert(resolved.rel.clone()) {
            continue;
        }
        if let Err(e) = ensure_parent_within_canonical(&resolved.abs, &canonical_dest)
            .and_then(|()| write_bytes_atomic(&resolved.abs, &data))
        {
            write_error = Some(e);
            break;
        }
        let len = data.len() as u64;
        files_written += 1;
        total_bytes = total_bytes.saturating_add(len);
        manifest.files.insert(
            resolved.rel,
            ManifestFile {
                sha256: sha256.clone(),
                size: i64::try_from(len).unwrap_or(i64::MAX),
                remote: sha256,
            },
        );
    }

    if let Some(err) = write_error {
        if files_written > 0 {
            // Persist what was already written (merged over untouched previous entries) so a
            // follow-up publish can still clean up files written before the failure.
            let mut partial_manifest = previous_manifest;
            partial_manifest.identity = manifest.identity;
            partial_manifest.published_at = manifest.published_at;
            partial_manifest.url = manifest.url;
            for (path, entry) in manifest.files {
                partial_manifest.files.insert(path, entry);
            }
            let salt_to_save = if is_protected {
                Some(folder_target.protect_salt.as_str())
            } else if !previous_salt.is_empty() {
                Some(previous_salt.as_str())
            } else {
                None
            };
            if let Err(manifest_err) =
                write_folder_manifest(&dest_norm, &canonical_dest, &partial_manifest, salt_to_save)
            {
                return Err(format!(
                    "{err}; failed to save publish manifest: {manifest_err}"
                ));
            }
        }
        return Err(err);
    }

    // Files of the previous publish that this one no longer has (a page made private, a plaintext
    // search index beside a now password-protected site) must not stay behind.
    let failed_removals =
        remove_stale_published_files(&canonical_dest, &previous_manifest, &manifest);
    for (relative, _) in &failed_removals {
        // (Kept in the manifest, so the next publish tries again.)
        if let Some(entry) = previous_manifest.files.get(relative) {
            manifest.files.insert(relative.clone(), entry.clone());
        }
    }

    let salt_to_save = is_protected.then_some(folder_target.protect_salt.as_str());
    write_folder_manifest(&dest_norm, &canonical_dest, &manifest, salt_to_save)?;
    if !failed_removals.is_empty() {
        let details: Vec<String> = failed_removals.into_iter().map(|(_, e)| e).collect();
        return Err(format!(
            "Published, but files of the previous publish could not be removed: {}",
            details.join("; ")
        ));
    }

    let index_path = format!("{dest_norm}/index.html");
    Ok(PublishFolderResult {
        files_written,
        total_bytes,
        protected: is_protected,
        output_path: dest_norm,
        index_path,
        excluded_count: prepared.excluded_paths.len(),
    })
}

// ---------------------------------------------------------------------------
// Tauri commands
// ---------------------------------------------------------------------------

/// Lists all built-in `brulion-io` importers (19 formats) and exporters (12 formats).
#[tauri::command]
pub fn io_list_capabilities() -> Result<IoCapabilitiesDto, String> {
    Ok(list_capabilities())
}

/// Runs a real `brulion-io` importer from OS disk into the active vault, refreshes `AppBackend`,
/// and emits `vault.changed` on `brulion:event`.
#[tauri::command]
pub async fn io_run_import<R: Runtime>(
    app: AppHandle<R>,
    request: ImportRunRequest,
) -> Result<ImportRunResult, String> {
    let vault_root = {
        let state = app.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend
            .active_vault_path()
            .map(str::to_owned)
            .ok_or_else(|| "No vault is currently open".to_owned())?
    };

    let is_dry_run = request.dry_run;
    let vault_for_work = vault_root.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        import_into_vault_blocking(&vault_for_work, &request)
    })
    .await
    .map_err(|e| format!("Import worker task failed: {e}"))??;

    if !is_dry_run {
        let app_for_refresh = app.clone();
        let vault_for_refresh = vault_root;
        let events = tauri::async_runtime::spawn_blocking(move || {
            let state = app_for_refresh.state::<Mutex<AppBackend>>();
            let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
            backend.on_external_change(&vault_for_refresh, Origin::Other);
            let mut drained = backend.drain_events();
            if !drained
                .iter()
                .any(|ev| matches!(ev, ShellEvent::VaultChanged { .. }))
            {
                drained.push(ShellEvent::VaultChanged {
                    vault_path: vault_for_refresh,
                    reason: VaultChangeReason::Pages,
                });
            }
            drained
        })
        .await
        .map_err(|e| format!("Import refresh task failed: {e}"))?;

        for ev in events {
            if let Err(e) = app.emit(SHELL_EVENT, ev) {
                log::warn!("cannot emit {SHELL_EVENT}: {e}");
            }
        }
    }

    Ok(result)
}

/// Analyzes a CSV/TSV file or folder on OS disk and returns inferred columns, encoding, and rows.
#[tauri::command]
pub async fn io_analyze_csv_file(
    request: AnalyzeCsvFileRequest,
) -> Result<IoCsvAnalysisResult, String> {
    tauri::async_runtime::spawn_blocking(move || analyze_csv_file_blocking(&request))
        .await
        .map_err(|e| format!("CSV analysis task failed: {e}"))?
}

/// Runs a real `brulion-io` exporter on the active vault and writes output files safely to disk.
#[tauri::command]
pub async fn io_run_export<R: Runtime>(
    app: AppHandle<R>,
    request: ExportRunRequest,
) -> Result<ExportRunResult, String> {
    let vault_root = {
        let state = app.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend
            .active_vault_path()
            .map(str::to_owned)
            .ok_or_else(|| "No vault is currently open".to_owned())?
    };

    tauri::async_runtime::spawn_blocking(move || export_vault_blocking(&vault_root, &request))
        .await
        .map_err(|e| format!("Export worker task failed: {e}"))?
}

/// Runs a dry-run static site publish preview for the active vault via `brulion-publish`.
#[tauri::command]
pub async fn publish_preview<R: Runtime>(
    app: AppHandle<R>,
    request: PublishRequest,
) -> Result<PublishPreviewResult, String> {
    let vault_root = {
        let state = app.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend
            .active_vault_path()
            .map(str::to_owned)
            .ok_or_else(|| "No vault is currently open".to_owned())?
    };

    tauri::async_runtime::spawn_blocking(move || publish_preview_blocking(&vault_root, &request))
        .await
        .map_err(|e| format!("Publish preview task failed: {e}"))?
}

/// Publishes the active vault (or selected page/tag) as a static HTML site to a local folder,
/// optionally encrypted with PBKDF2-HMAC-SHA256 + AES-256-GCM (`BRL1`).
#[tauri::command]
pub async fn publish_to_folder<R: Runtime>(
    app: AppHandle<R>,
    request: PublishFolderRequest,
) -> Result<PublishFolderResult, String> {
    let vault_root = {
        let state = app.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend
            .active_vault_path()
            .map(str::to_owned)
            .ok_or_else(|| "No vault is currently open".to_owned())?
    };

    tauri::async_runtime::spawn_blocking(move || publish_to_folder_blocking(&vault_root, &request))
        .await
        .map_err(|e| format!("Publish worker task failed: {e}"))?
}

// ---------------------------------------------------------------------------
// Remote & Saved Publish Targets (`brulion-publish` + `brulion-github`)
// ---------------------------------------------------------------------------

/// Public DTO for a saved publishing target (never exposes secrets).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishTargetDto {
    pub id: String,
    pub name: String,
    pub kind: SavedPublishTargetKind,
    pub host_kind: GitHostKind,
    pub api_base: String,
    pub owner: String,
    pub repo: String,
    pub branch: String,
    pub subpath: String,
    pub has_token: bool,
    pub custom_url: String,
    pub dav_url: String,
    pub remote_path: String,
    pub username: String,
    pub has_password: bool,
    pub nextcloud_share: bool,
    pub has_share_password: bool,
    pub share_expiry: String,
    pub local_path: String,
    pub last_published_at: Option<String>,
    pub last_url: Option<String>,
    pub last_share_url: Option<String>,
    pub last_status: String,
    pub last_error: Option<String>,
}

impl From<&PersistedPublishTarget> for PublishTargetDto {
    fn from(t: &PersistedPublishTarget) -> Self {
        Self {
            id: t.id.clone(),
            name: t.name.clone(),
            kind: t.kind,
            host_kind: t.host_kind,
            api_base: t.api_base.clone(),
            owner: t.owner.clone(),
            repo: t.repo.clone(),
            branch: t.branch.clone(),
            subpath: t.subpath.clone(),
            has_token: !t.token.is_empty(),
            custom_url: t.custom_url.clone(),
            dav_url: t.dav_url.clone(),
            remote_path: t.remote_path.clone(),
            username: t.username.clone(),
            has_password: !t.password.is_empty(),
            nextcloud_share: t.nextcloud_share,
            has_share_password: !t.share_password.is_empty(),
            share_expiry: t.share_expiry.clone(),
            local_path: t.local_path.clone(),
            last_published_at: t.last_published_at.clone(),
            last_url: t.last_url.clone(),
            last_share_url: t.last_share_url.clone(),
            last_status: t.last_status.clone(),
            last_error: t.last_error.clone(),
        }
    }
}

/// Request payload for `publish_save_target` and `publish_test_target`.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishTargetSaveRequest {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub kind: SavedPublishTargetKind,
    #[serde(default)]
    pub host_kind: GitHostKind,
    #[serde(default)]
    pub api_base: String,
    #[serde(default)]
    pub owner: String,
    #[serde(default)]
    pub repo: String,
    #[serde(default)]
    pub branch: String,
    #[serde(default)]
    pub subpath: String,
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub custom_url: String,
    #[serde(default)]
    pub dav_url: String,
    #[serde(default)]
    pub remote_path: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub nextcloud_share: bool,
    #[serde(default)]
    pub share_password: Option<String>,
    #[serde(default)]
    pub share_expiry: String,
    #[serde(default)]
    pub local_path: String,
}

impl fmt::Debug for PublishTargetSaveRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PublishTargetSaveRequest")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("kind", &self.kind)
            .field("host_kind", &self.host_kind)
            .field("owner", &self.owner)
            .field("repo", &self.repo)
            .field(
                "has_token",
                &self.token.as_deref().is_some_and(|s| !s.is_empty()),
            )
            .field(
                "has_password",
                &self.password.as_deref().is_some_and(|s| !s.is_empty()),
            )
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishTargetTestResult {
    pub ok: bool,
    pub message: String,
    pub is_nextcloud: bool,
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishTargetRunRequest {
    pub target_id: String,
    #[serde(default)]
    pub scope: PublishScopeKind,
    #[serde(default)]
    pub page_id: Option<String>,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub site_title: String,
    #[serde(default = "default_true")]
    pub include_attachments: bool,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub password_hint: Option<String>,
    #[serde(default)]
    pub force: bool,
}

impl fmt::Debug for PublishTargetRunRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PublishTargetRunRequest")
            .field("target_id", &self.target_id)
            .field("scope", &self.scope)
            .field("force", &self.force)
            .field(
                "has_password",
                &self.password.as_deref().is_some_and(|p| !p.is_empty()),
            )
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishTargetRunResult {
    pub ok: bool,
    pub target_id: String,
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub share_url: Option<String>,
    pub files_written: usize,
    pub uploaded: usize,
    pub updated: usize,
    pub deleted: usize,
    pub unchanged: usize,
    pub conflicts: usize,
    pub protected: bool,
    pub excluded_count: usize,
    pub warnings: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

fn state_path_from_app<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_config_dir()
        .or_else(|_| app.path().app_data_dir())
        .map_err(|e| format!("Cannot resolve app config directory: {e}"))?;
    Ok(vault_state_path(&dir))
}

fn validate_publish_target_id(target_id: &str) -> Result<String, String> {
    let trimmed = target_id.trim();
    if trimmed.is_empty() {
        return Err("Publish target id must not be empty".to_owned());
    }
    if trimmed == "."
        || trimmed == ".."
        || trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('\0')
        || trimmed.contains(':')
        || trimmed.chars().any(char::is_control)
    {
        return Err(format!("Invalid publish target id: {trimmed}"));
    }
    Ok(trimmed.to_owned())
}

fn manifest_file_for_target(state_path: &Path, target_id: &str) -> Result<PathBuf, String> {
    let safe_id = validate_publish_target_id(target_id)?;
    let base = state_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    Ok(base
        .join("publish-manifests")
        .join(format!("{safe_id}.json")))
}

fn load_target_manifest(state_path: &Path, target_id: &str) -> PublishManifest {
    let Ok(path) = manifest_file_for_target(state_path, target_id) else {
        return PublishManifest::default();
    };
    let Ok(bytes) = fs::read(path) else {
        return PublishManifest::default();
    };
    match parse_qt_json(&bytes) {
        Ok(val) => manifest_from_json(&val),
        Err(_) => PublishManifest::default(),
    }
}

fn save_target_manifest(
    state_path: &Path,
    target_id: &str,
    manifest: &PublishManifest,
) -> Result<(), String> {
    let path = manifest_file_for_target(state_path, target_id)?;
    let json = to_json(
        &QtJsonValue::Object(manifest_to_json(manifest)),
        JsonFormat::Indented,
    );
    write_bytes_atomic(&path, json.as_bytes())
}

fn protect_salt_file_for_target(state_path: &Path, target_id: &str) -> Result<PathBuf, String> {
    let safe_id = validate_publish_target_id(target_id)?;
    let base = state_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    Ok(base
        .join("publish-manifests")
        .join(format!("{safe_id}.protect-salt.json")))
}

fn load_target_protect_salt(state_path: &Path, target_id: &str) -> String {
    let Ok(path) = protect_salt_file_for_target(state_path, target_id) else {
        return String::new();
    };
    let Ok(bytes) = fs::read(path) else {
        return String::new();
    };
    match parse_qt_json(&bytes) {
        Ok(val) => val.get("protectSalt").to_qstring().trim().to_owned(),
        Err(_) => String::new(),
    }
}

fn save_target_protect_salt(
    state_path: &Path,
    target_id: &str,
    protect_salt: &str,
) -> Result<(), String> {
    let path = protect_salt_file_for_target(state_path, target_id)?;
    let mut obj = QtJsonObject::new();
    obj.insert("version", 1);
    obj.insert("protectSalt", protect_salt);
    let json = to_json(&QtJsonValue::Object(obj), JsonFormat::Indented);
    write_bytes_atomic(&path, json.as_bytes())
}

fn remove_target_protect_salt(state_path: &Path, target_id: &str) {
    if let Ok(path) = protect_salt_file_for_target(state_path, target_id) {
        let _ = fs::remove_file(path);
    }
}

fn resolve_target_protect_salt(
    state_path: &Path,
    target: &PersistedPublishTarget,
    is_protected: bool,
) -> Result<Vec<u8>, String> {
    if !is_protected {
        return Ok(Vec::new());
    }
    let (mut pt, _) = to_brulion_publish_target(target);
    pt.protect = true;
    pt.protect_salt = load_target_protect_salt(state_path, &target.id);
    if ensure_protect_salt(&mut pt) {
        save_target_protect_salt(state_path, &target.id, &pt.protect_salt)?;
    }
    decode_base64(&pt.protect_salt, Base64Mode::Strict)
        .ok_or_else(|| "Invalid persisted publish protection salt".to_owned())
}

fn is_nextcloud_server(dav_url: &str, nextcloud_share: bool) -> bool {
    let lower = dav_url.to_ascii_lowercase();
    nextcloud_share
        || lower.contains("/remote.php/dav")
        || lower.contains("/nextcloud")
        || lower.contains("nextcloud")
}

fn parse_iso_date_opt(raw: &str) -> Option<Date> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parts: Vec<&str> = trimmed.split('-').collect();
    if parts.len() != 3 {
        return None;
    }
    let y: i16 = parts[0].parse().ok()?;
    let m: i8 = parts[1].parse().ok()?;
    let d: i8 = parts[2].parse().ok()?;
    jiff::civil::Date::new(y, m, d).ok()
}

fn to_brulion_publish_target(t: &PersistedPublishTarget) -> (PublishTarget, PublishCredentials) {
    let mut pt = PublishTarget {
        id: t.id.clone(),
        name: t.name.clone(),
        site_url: t.custom_url.clone(),
        ..PublishTarget::default()
    };
    let mut creds = PublishCredentials::default();

    match t.kind {
        SavedPublishTargetKind::Local => {
            pt.kind = TargetKind::Folder;
            pt.path.clone_from(&t.local_path);
        }
        SavedPublishTargetKind::Git => {
            pt.kind = TargetKind::GitHubPages;
            pt.repository = format!("{}/{}", t.owner.trim(), t.repo.trim());
            pt.branch = if t.branch.trim().is_empty() {
                "gh-pages".to_owned()
            } else {
                t.branch.trim().to_owned()
            };
            pt.folder = t.subpath.trim().trim_matches('/').to_owned();
            creds.token.clone_from(&t.token);
        }
        SavedPublishTargetKind::Webdav => {
            pt.username.clone_from(&t.username);
            creds.password.clone_from(&t.password);
            if is_nextcloud_server(&t.dav_url, t.nextcloud_share) {
                pt.kind = TargetKind::Nextcloud;
                pt.server = t
                    .dav_url
                    .split("/remote.php/dav")
                    .next()
                    .unwrap_or(&t.dav_url)
                    .trim_end_matches('/')
                    .to_owned();
                pt.folder = t.remote_path.trim().trim_matches('/').to_owned();
                pt.share = t.nextcloud_share;
                pt.share_expires = parse_iso_date_opt(&t.share_expiry);
                pt.share_password = !t.share_password.is_empty();
                creds.share_password.clone_from(&t.share_password);
            } else {
                pt.kind = TargetKind::WebDav;
                let base = t.dav_url.trim_end_matches('/');
                let sub = t.remote_path.trim().trim_matches('/');
                pt.url = if sub.is_empty() {
                    base.to_owned()
                } else {
                    format!("{base}/{sub}")
                };
            }
        }
    }
    (pt, creds)
}

fn default_target_display_name(req: &PublishTargetSaveRequest) -> String {
    if !req.name.trim().is_empty() {
        return req.name.trim().to_owned();
    }
    match req.kind {
        SavedPublishTargetKind::Local => req.local_path.trim().to_owned(),
        SavedPublishTargetKind::Git => {
            let branch = if req.branch.trim().is_empty() {
                "gh-pages"
            } else {
                req.branch.trim()
            };
            format!("{}/{} · {}", req.owner.trim(), req.repo.trim(), branch)
        }
        SavedPublishTargetKind::Webdav => {
            let host = req
                .dav_url
                .trim()
                .trim_start_matches("https://")
                .trim_start_matches("http://")
                .trim_end_matches('/');
            if req.remote_path.trim().is_empty() {
                host.to_owned()
            } else {
                format!("{host}/{}", req.remote_path.trim().trim_matches('/'))
            }
        }
    }
}

/// Default GitHub REST API base URL used when `PersistedPublishTarget::api_base` is blank.
const DEFAULT_GITHUB_PUBLISH_API_URL: &str = "https://api.github.com";

/// Returns the `(SavedPublishTargetKind::Git, host_kind, normalized_origin)` secret binding
/// for a Git publish target, defaulting a blank `api_base` per `host_kind` to its default API
/// origin. Returns `None` for non-Git targets or when `api_base` is malformed, schemeless, or
/// uses a non-HTTP(S) scheme.
fn git_publish_token_destination(
    kind: SavedPublishTargetKind,
    host_kind: GitHostKind,
    api_base: &str,
) -> Option<(SavedPublishTargetKind, GitHostKind, String)> {
    if kind != SavedPublishTargetKind::Git {
        return None;
    }
    let trimmed = api_base.trim();
    let effective = if trimmed.is_empty() {
        match host_kind {
            GitHostKind::Github => DEFAULT_GITHUB_PUBLISH_API_URL,
            GitHostKind::Gitlab | GitHostKind::Forgejo => host_kind.default_server_url(),
        }
    } else {
        trimmed
    };
    crate::integrations::http_origin(effective).map(|origin| (kind, host_kind, origin))
}

/// Returns the `(SavedPublishTargetKind::Webdav, normalized_origin)` secret binding for a
/// WebDAV/Nextcloud publish target, or `None` for non-WebDAV targets or when `dav_url` is
/// empty, malformed, schemeless, or uses a non-HTTP(S) scheme.
fn webdav_publish_secret_destination(
    kind: SavedPublishTargetKind,
    dav_url: &str,
) -> Option<(SavedPublishTargetKind, String)> {
    if kind != SavedPublishTargetKind::Webdav {
        return None;
    }
    crate::integrations::http_origin(dav_url).map(|origin| (kind, origin))
}

fn validate_publish_target_request(t: &PersistedPublishTarget) -> Result<(), String> {
    match t.kind {
        SavedPublishTargetKind::Local => {
            if t.local_path.trim().is_empty() {
                return Err("Local destination folder is required".to_owned());
            }
        }
        SavedPublishTargetKind::Git => {
            if t.owner.trim().is_empty() || t.repo.trim().is_empty() {
                return Err("Repository owner and name are required".to_owned());
            }
            if git_publish_token_destination(t.kind, t.host_kind, &t.api_base).is_none() {
                return Err("Enter a full https:// Git API base URL".to_owned());
            }
            if t.token.trim().is_empty() {
                return Err("Access token is required for Git Pages publishing".to_owned());
            }
        }
        SavedPublishTargetKind::Webdav => {
            if webdav_publish_secret_destination(t.kind, &t.dav_url).is_none() {
                return Err("Enter a full https:// WebDAV or Nextcloud server URL".to_owned());
            }
        }
    }
    Ok(())
}

fn build_site_for_target(
    vault_root: &str,
    request: &PublishTargetRunRequest,
    protect_salt: &[u8],
) -> Result<(SiteBuild, bool, usize), String> {
    let mut prepared = prepare_publish_input(
        vault_root,
        request.scope,
        request.page_id.as_deref(),
        request.tag.as_deref(),
        &request.site_title,
        request.include_attachments,
    )?;

    let password = request.password.as_deref().filter(|p| !p.is_empty());
    let is_protected = password.is_some();

    let build = build_site_with_protection(
        &mut prepared,
        password,
        request.password_hint.as_deref(),
        protect_salt,
    )?;
    if build.files.is_empty() {
        return Err("No publishable pages matched the selected scope".to_owned());
    }
    Ok((build, is_protected, prepared.excluded_paths.len()))
}

fn run_publisher_blocking(
    target: &PublishTarget,
    creds: &PublishCredentials,
    site: Option<&SiteBuild>,
    manifest: &PublishManifest,
    op: &str,
    force: bool,
    handle: Option<tauri::async_runtime::RuntimeHandle>,
) -> Result<PublishReport, String> {
    let lp = SyncEventLoop::new();
    let http: Option<Rc<dyn brulion_host::Http>> = if target.kind == TargetKind::Folder {
        None
    } else {
        let handle = handle.ok_or_else(|| "Missing async runtime handle".to_owned())?;
        let client = build_http_client()?;
        Some(Rc::new(ReqwestHostHttp::new(
            client,
            Rc::new(handle),
            lp.post(),
        )))
    };
    let clock = Arc::new(SystemHostClock::new());
    let publisher = Publisher::new(http, lp.post(), clock);
    let outcome: Rc<RefCell<Option<PublishReport>>> = Rc::new(RefCell::new(None));
    let slot = Rc::clone(&outcome);
    let done = Box::new(move |report: PublishReport| {
        *slot.borrow_mut() = Some(report);
    });

    match op {
        "preview" => {
            let empty = SiteBuild::default();
            publisher.preview(target, site.unwrap_or(&empty), manifest, creds, done);
        }
        "unpublish" => {
            publisher.unpublish(target, manifest, creds, force, done);
        }
        _ => {
            let s = site.ok_or_else(|| "Missing site build for publish".to_owned())?;
            publisher.publish(target, s, manifest, creds, force, done);
        }
    }

    lp.run_until(|| outcome.borrow().is_some());
    outcome
        .borrow_mut()
        .take()
        .ok_or_else(|| "Publisher ended without a report".to_owned())
}

fn resolve_git_publish_server(target: &PersistedPublishTarget) -> String {
    if !target.api_base.trim().is_empty() {
        return target.api_base.trim().trim_end_matches('/').to_owned();
    }
    match target.host_kind {
        GitHostKind::Github => DEFAULT_GITHUB_PUBLISH_API_URL.to_owned(),
        GitHostKind::Gitlab | GitHostKind::Forgejo => {
            target.host_kind.default_server_url().to_owned()
        }
    }
}

fn to_gh_host_kind(kind: GitHostKind) -> GhHostKind {
    match kind {
        GitHostKind::Github => GhHostKind::GitHub,
        GitHostKind::Gitlab => GhHostKind::GitLab,
        GitHostKind::Forgejo => GhHostKind::Forgejo,
    }
}

fn run_gitlab_or_forgejo_publish_blocking(
    target: &PersistedPublishTarget,
    site: &SiteBuild,
    manifest: &PublishManifest,
    unpublish: bool,
    handle: tauri::async_runtime::RuntimeHandle,
) -> Result<(PublishTargetRunResult, PublishManifest, bool), String> {
    let client = build_http_client()?;
    let lp = SyncEventLoop::new();
    let http: Rc<dyn brulion_host::Http> =
        Rc::new(ReqwestHostHttp::new(client, Rc::new(handle), lp.post()));
    let server = resolve_git_publish_server(target);
    let server_url = Url::new(&server);
    let host = make_host(
        to_gh_host_kind(target.host_kind),
        http,
        lp.post(),
        &server_url,
    );
    host.set_token(target.token.trim());

    let repo_id = RepoId::new(target.owner.trim(), target.repo.trim());
    let branch = if target.branch.trim().is_empty() {
        "pages".to_owned()
    } else {
        target.branch.trim().to_owned()
    };

    // Fetch current branch head (if it exists).
    let head_res: Rc<RefCell<Option<Result<String, String>>>> = Rc::new(RefCell::new(None));
    let head_slot = Rc::clone(&head_res);
    host.branch(
        &repo_id,
        &branch,
        "",
        Box::new(move |err, info, _not_modified| {
            if err.is_error() {
                if err.code == brulion_github::ErrorCode::NotFound {
                    *head_slot.borrow_mut() = Some(Ok(String::new()));
                } else {
                    *head_slot.borrow_mut() = Some(Err(err.message));
                }
            } else {
                *head_slot.borrow_mut() = Some(Ok(info.commit));
            }
        }),
    );
    lp.run_until(|| head_res.borrow().is_some());
    let parent_sha = head_res
        .borrow_mut()
        .take()
        .unwrap_or_else(|| Err("Branch lookup failed".to_owned()))?;

    let prefix = target.subpath.trim().trim_matches('/');
    let join_prefix = |rel: &str| -> String {
        if prefix.is_empty() {
            rel.to_owned()
        } else {
            format!("{prefix}/{rel}")
        }
    };

    let mut changes: Vec<FileChange> = Vec::new();
    let mut new_manifest = manifest.clone();
    let mut uploaded = 0usize;
    let mut updated = 0usize;
    let mut deleted = 0usize;
    let mut unchanged = 0usize;

    if unpublish {
        for rel in manifest.files.keys() {
            changes.push(FileChange {
                path: join_prefix(rel),
                bytes: Vec::new(),
                removed: true,
                mode: FILE_MODE.to_owned(),
                base: String::new(),
            });
            deleted += 1;
        }
        new_manifest.files.clear();
    } else {
        let mut live_paths = HashSet::new();
        for f in &site.files {
            live_paths.insert(f.path.clone());
            let prev = manifest.files.get(&f.path);
            if prev.is_some_and(|p| p.sha256 == f.sha256) {
                unchanged += 1;
                continue;
            }
            if prev.is_some() {
                updated += 1;
            } else {
                uploaded += 1;
            }
            changes.push(FileChange {
                path: join_prefix(&f.path),
                bytes: f.data.clone(),
                removed: false,
                mode: FILE_MODE.to_owned(),
                base: String::new(),
            });
            new_manifest.files.insert(
                f.path.clone(),
                ManifestFile {
                    sha256: f.sha256.clone(),
                    size: i64::try_from(f.data.len()).unwrap_or(i64::MAX),
                    remote: f.sha256.clone(),
                },
            );
        }
        let stale: Vec<String> = manifest
            .files
            .keys()
            .filter(|k| !live_paths.contains(*k))
            .cloned()
            .collect();
        for rel in stale {
            changes.push(FileChange {
                path: join_prefix(&rel),
                bytes: Vec::new(),
                removed: true,
                mode: FILE_MODE.to_owned(),
                base: String::new(),
            });
            new_manifest.files.remove(&rel);
            deleted += 1;
        }
    }

    if !changes.is_empty() {
        let commit_res: Rc<RefCell<Option<Result<String, String>>>> = Rc::new(RefCell::new(None));
        let commit_slot = Rc::clone(&commit_res);
        let msg = if unpublish {
            "Unpublish Brulion site"
        } else {
            "Publish Brulion site"
        };
        host.commit_files(
            &repo_id,
            &branch,
            &parent_sha,
            &changes,
            msg,
            Box::new(move |err, res| {
                if err.is_error() {
                    *commit_slot.borrow_mut() = Some(Err(err.message));
                } else {
                    *commit_slot.borrow_mut() = Some(Ok(res.commit));
                }
            }),
        );
        lp.run_until(|| commit_res.borrow().is_some());
        commit_res
            .borrow_mut()
            .take()
            .unwrap_or_else(|| Err("Commit failed".to_owned()))?;
    }

    let site_url = if !target.custom_url.trim().is_empty() {
        target.custom_url.trim().to_owned()
    } else {
        match target.host_kind {
            GitHostKind::Gitlab => {
                format!(
                    "https://{}.gitlab.io/{}/",
                    target.owner.trim(),
                    target.repo.trim()
                )
            }
            GitHostKind::Forgejo => {
                let host_base = server
                    .trim_start_matches("https://")
                    .trim_start_matches("http://")
                    .trim_end_matches('/');
                if host_base.eq_ignore_ascii_case("codeberg.org") {
                    format!(
                        "https://{}.codeberg.page/{}/",
                        target.owner.trim(),
                        target.repo.trim()
                    )
                } else {
                    format!("{server}/{}/{}", target.owner.trim(), target.repo.trim())
                }
            }
            GitHostKind::Github => {
                default_pages_url(&format!("{}/{}", target.owner.trim(), target.repo.trim()))
            }
        }
    };

    let manifest_changed = !changes.is_empty();
    Ok((
        PublishTargetRunResult {
            ok: true,
            target_id: target.id.clone(),
            url: site_url,
            share_url: None,
            files_written: uploaded + updated,
            uploaded,
            updated,
            deleted,
            unchanged,
            conflicts: 0,
            protected: false,
            excluded_count: 0,
            warnings: Vec::new(),
            error: None,
        },
        new_manifest,
        manifest_changed,
    ))
}

#[tauri::command]
pub fn publish_list_targets<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Vec<PublishTargetDto>, String> {
    let state_path = state_path_from_app(&app)?;
    let targets = load_publish_targets(&state_path);
    Ok(targets.iter().map(PublishTargetDto::from).collect())
}

/// Merges a UI save request into an optional existing saved publish target.
///
/// Stored secrets are bound to their target kind and normalized HTTP(S) origin:
/// - Git `token` is preserved only when both `existing` and `request` resolve to the same
///   `(SavedPublishTargetKind::Git, host_kind, normalized HTTP(S) API origin)` and no
///   replacement token is supplied.
/// - WebDAV/Nextcloud `password` and `share_password` are preserved only when both `existing`
///   and `request` resolve to the same `(SavedPublishTargetKind::Webdav, normalized HTTP(S)
///   origin of dav_url)` and no replacement value is supplied.
///
/// Malformed or non-HTTP(S) URLs fail closed (never carrying over stored secrets), and secrets
/// belonging to a different target kind are always cleared.
pub fn merge_saved_publish_target(
    existing: Option<&PersistedPublishTarget>,
    target_id: String,
    request: &PublishTargetSaveRequest,
) -> PersistedPublishTarget {
    let same_git_destination = existing.is_some_and(|prev| {
        matches!(
            (
                git_publish_token_destination(prev.kind, prev.host_kind, &prev.api_base),
                git_publish_token_destination(request.kind, request.host_kind, &request.api_base),
            ),
            (Some(prev_dest), Some(next_dest)) if prev_dest == next_dest
        )
    });
    let same_webdav_destination = existing.is_some_and(|prev| {
        matches!(
            (
                webdav_publish_secret_destination(prev.kind, &prev.dav_url),
                webdav_publish_secret_destination(request.kind, &request.dav_url),
            ),
            (Some(prev_dest), Some(next_dest)) if prev_dest == next_dest
        )
    });

    let token = if request.kind != SavedPublishTargetKind::Git {
        String::new()
    } else {
        match request.token.as_deref() {
            Some(tok) if !tok.trim().is_empty() => tok.trim().to_owned(),
            _ if same_git_destination => existing.map_or_else(String::new, |e| e.token.clone()),
            _ => String::new(),
        }
    };
    let password = if request.kind != SavedPublishTargetKind::Webdav {
        String::new()
    } else {
        match request.password.as_deref() {
            Some(pwd) if !pwd.is_empty() => pwd.to_owned(),
            _ if same_webdav_destination => {
                existing.map_or_else(String::new, |e| e.password.clone())
            }
            _ => String::new(),
        }
    };
    let share_password = if request.kind != SavedPublishTargetKind::Webdav {
        String::new()
    } else {
        match request.share_password.as_deref() {
            Some(pwd) if !pwd.is_empty() => pwd.to_owned(),
            _ if same_webdav_destination => {
                existing.map_or_else(String::new, |e| e.share_password.clone())
            }
            _ => String::new(),
        }
    };

    let mut persisted = PersistedPublishTarget {
        id: target_id,
        name: default_target_display_name(request),
        kind: request.kind,
        host_kind: request.host_kind,
        api_base: request.api_base.clone(),
        owner: request.owner.clone(),
        repo: request.repo.clone(),
        branch: request.branch.clone(),
        subpath: request.subpath.clone(),
        token,
        custom_url: request.custom_url.clone(),
        dav_url: request.dav_url.clone(),
        remote_path: request.remote_path.clone(),
        username: request.username.clone(),
        password,
        nextcloud_share: request.nextcloud_share,
        share_password,
        share_expiry: request.share_expiry.clone(),
        local_path: request.local_path.clone(),
        last_published_at: existing.and_then(|e| e.last_published_at.clone()),
        last_url: existing.and_then(|e| e.last_url.clone()),
        last_share_url: existing.and_then(|e| e.last_share_url.clone()),
        last_status: existing
            .map(|e| e.last_status.clone())
            .unwrap_or_else(|| "never".to_owned()),
        last_error: existing.and_then(|e| e.last_error.clone()),
    };
    persisted.normalize();
    persisted
}

/// Resolves the effective publish target candidate for `publish_test_target` without mutating
/// persisted targets. Reuses stored secrets from the matching saved target only when the target
/// kind and normalized HTTP(S) origin match (via [`merge_saved_publish_target`]), never sending
/// stored credentials to an unsaved different server origin.
pub fn resolve_publish_test_target(
    existing_targets: &[PersistedPublishTarget],
    request: &PublishTargetSaveRequest,
) -> PersistedPublishTarget {
    let trimmed_id = request
        .id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty());
    let existing = trimmed_id.and_then(|id| existing_targets.iter().find(|t| t.id == id));
    let target_id = trimmed_id.unwrap_or("test").to_owned();
    let mut candidate = merge_saved_publish_target(existing, target_id, request);
    candidate.last_published_at = None;
    candidate.last_url = None;
    candidate.last_share_url = None;
    candidate.last_status = String::new();
    candidate.last_error = None;
    candidate
}

#[tauri::command]
pub fn publish_save_target<R: Runtime>(
    app: AppHandle<R>,
    request: PublishTargetSaveRequest,
) -> Result<PublishTargetDto, String> {
    let state_path = state_path_from_app(&app)?;
    let mut targets = load_publish_targets(&state_path);

    let target_id = match request
        .id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => validate_publish_target_id(raw)?,
        None => new_target_id(),
    };

    let existing = targets.iter().find(|t| t.id == target_id);
    let persisted = merge_saved_publish_target(existing, target_id.clone(), &request);
    validate_publish_target_request(&persisted)?;

    let dto = PublishTargetDto::from(&persisted);
    if let Some(slot) = targets.iter_mut().find(|t| t.id == target_id) {
        *slot = persisted;
    } else {
        targets.push(persisted);
    }
    save_publish_targets(&state_path, &targets)?;
    Ok(dto)
}

#[tauri::command]
pub fn publish_delete_target<R: Runtime>(
    app: AppHandle<R>,
    target_id: String,
) -> Result<bool, String> {
    let safe_id = validate_publish_target_id(&target_id)?;
    let state_path = state_path_from_app(&app)?;
    let mut targets = load_publish_targets(&state_path);
    let before = targets.len();
    targets.retain(|t| t.id != safe_id);
    let removed = targets.len() < before;
    if removed {
        save_publish_targets(&state_path, &targets)?;
        let mf = manifest_file_for_target(&state_path, &safe_id)?;
        let _ = fs::remove_file(mf);
        remove_target_protect_salt(&state_path, &safe_id);
    }
    Ok(removed)
}

#[tauri::command]
pub async fn publish_test_target<R: Runtime>(
    app: AppHandle<R>,
    request: PublishTargetSaveRequest,
) -> Result<PublishTargetTestResult, String> {
    let state_path = state_path_from_app(&app)?;
    let targets = load_publish_targets(&state_path);
    let candidate = resolve_publish_test_target(&targets, &request);
    if let Err(err) = validate_publish_target_request(&candidate) {
        return Ok(PublishTargetTestResult {
            ok: false,
            message: err,
            is_nextcloud: false,
        });
    }

    let handle = tauri::async_runtime::handle();
    tauri::async_runtime::spawn_blocking(move || match candidate.kind {
        SavedPublishTargetKind::Local => {
            let path = validate_external_path(&candidate.local_path, "Local path")?;
            if path.is_file() {
                return Ok(PublishTargetTestResult {
                    ok: false,
                    message: "Path points to a file instead of a directory".to_owned(),
                    is_nextcloud: false,
                });
            }
            Ok(PublishTargetTestResult {
                ok: true,
                message: "Local folder is ready".to_owned(),
                is_nextcloud: false,
            })
        }
        SavedPublishTargetKind::Git if candidate.host_kind != GitHostKind::Github => {
            let client = build_http_client()?;
            let lp = SyncEventLoop::new();
            let http: Rc<dyn brulion_host::Http> =
                Rc::new(ReqwestHostHttp::new(client, Rc::new(handle), lp.post()));
            let server = resolve_git_publish_server(&candidate);
            let server_url = Url::new(&server);
            let host = make_host(
                to_gh_host_kind(candidate.host_kind),
                http,
                lp.post(),
                &server_url,
            );
            host.set_token(candidate.token.trim());
            let repo_id = RepoId::new(candidate.owner.trim(), candidate.repo.trim());
            let res: Rc<RefCell<Option<Result<String, String>>>> = Rc::new(RefCell::new(None));
            let slot = Rc::clone(&res);
            host.repository(
                &repo_id,
                Box::new(move |err, repo| {
                    if err.is_error() {
                        *slot.borrow_mut() = Some(Err(err.message));
                    } else {
                        *slot.borrow_mut() =
                            Some(Ok(format!("Connected to {}", repo.id.full_name())));
                    }
                }),
            );
            lp.run_until(|| res.borrow().is_some());
            match res.borrow_mut().take() {
                Some(Ok(msg)) => Ok(PublishTargetTestResult {
                    ok: true,
                    message: msg,
                    is_nextcloud: false,
                }),
                Some(Err(err)) => Ok(PublishTargetTestResult {
                    ok: false,
                    message: err,
                    is_nextcloud: false,
                }),
                None => Ok(PublishTargetTestResult {
                    ok: false,
                    message: "Connection test timed out".to_owned(),
                    is_nextcloud: false,
                }),
            }
        }
        _ => {
            let is_nc = candidate.kind == SavedPublishTargetKind::Webdav
                && is_nextcloud_server(&candidate.dav_url, candidate.nextcloud_share);
            let (pt, creds) = to_brulion_publish_target(&candidate);
            let report = run_publisher_blocking(
                &pt,
                &creds,
                None,
                &PublishManifest::default(),
                "preview",
                false,
                Some(handle),
            )?;
            if !report.error_code.is_empty() {
                Ok(PublishTargetTestResult {
                    ok: false,
                    message: error_text(&report.error_code, &report.error),
                    is_nextcloud: is_nc,
                })
            } else if !report.remote_error_code.is_empty() {
                Ok(PublishTargetTestResult {
                    ok: false,
                    message: error_text(&report.remote_error_code, &report.remote_error),
                    is_nextcloud: is_nc,
                })
            } else {
                Ok(PublishTargetTestResult {
                    ok: true,
                    message: "Connection works".to_owned(),
                    is_nextcloud: is_nc,
                })
            }
        }
    })
    .await
    .map_err(|e| format!("Publish connection test failed: {e}"))?
}

fn format_report_warnings(codes: &[String], details: &[String]) -> Vec<String> {
    codes
        .iter()
        .enumerate()
        .map(|(i, code)| {
            let detail = details.get(i).map_or("", String::as_str);
            if detail.is_empty() {
                code.clone()
            } else {
                format!("{code}: {detail}")
            }
        })
        .collect()
}

fn persist_target_manifest_if_changed(
    state_path: &Path,
    target_id: &str,
    manifest: &PublishManifest,
    manifest_changed: bool,
    res: &mut PublishTargetRunResult,
) {
    if !manifest_changed {
        return;
    }
    if let Err(save_err) = save_target_manifest(state_path, target_id, manifest) {
        res.ok = false;
        res.error = Some(match res.error.take() {
            Some(existing) if !existing.is_empty() => {
                format!("{existing}; failed to save publish manifest: {save_err}")
            }
            _ => format!("Failed to save publish manifest: {save_err}"),
        });
    }
}

fn publish_target_blocking(
    vault_root: &str,
    state_path: &Path,
    target: &PersistedPublishTarget,
    request: &PublishTargetRunRequest,
    handle: Option<tauri::async_runtime::RuntimeHandle>,
) -> Result<PublishTargetRunResult, String> {
    let is_protected = request.password.as_deref().is_some_and(|p| !p.is_empty());
    let protect_salt = resolve_target_protect_salt(state_path, target, is_protected)?;
    let (site, is_protected, excluded_count) =
        build_site_for_target(vault_root, request, &protect_salt)?;
    let manifest = load_target_manifest(state_path, &target.id);

    let (mut res, next_manifest, manifest_changed) = if target.kind == SavedPublishTargetKind::Git
        && target.host_kind != GitHostKind::Github
    {
        let handle = handle.ok_or_else(|| "Missing async runtime handle".to_owned())?;
        let (mut r, mf, changed) =
            run_gitlab_or_forgejo_publish_blocking(target, &site, &manifest, false, handle)?;
        r.protected = is_protected;
        r.excluded_count = excluded_count;
        (r, mf, changed)
    } else {
        let (pt, creds) = to_brulion_publish_target(target);
        let report = run_publisher_blocking(
            &pt,
            &creds,
            Some(&site),
            &manifest,
            "publish",
            request.force,
            handle,
        )?;
        let err_msg = if !report.ok {
            Some(error_text(&report.error_code, &report.error))
        } else {
            None
        };
        let share_url = if pt.kind == TargetKind::Nextcloud && pt.share && !report.url.is_empty() {
            Some(report.url.clone())
        } else {
            None
        };
        let r = PublishTargetRunResult {
            ok: report.ok,
            target_id: target.id.clone(),
            url: report.url.clone(),
            share_url,
            files_written: report.uploaded + report.updated,
            uploaded: report.uploaded,
            updated: report.updated,
            deleted: report.deleted,
            unchanged: report.unchanged,
            conflicts: report.conflicts.len(),
            protected: is_protected,
            excluded_count,
            warnings: format_report_warnings(&report.warning_codes, &report.warning_details),
            error: err_msg,
        };
        (r, report.manifest, report.manifest_changed)
    };

    persist_target_manifest_if_changed(
        state_path,
        &target.id,
        &next_manifest,
        manifest_changed,
        &mut res,
    );
    if res.ok && !is_protected {
        remove_target_protect_salt(state_path, &target.id);
    }

    if !res.ok && res.error.is_none() {
        res.error = Some("Publishing failed".to_owned());
    }

    let now_str = format!("{}", TimeZone::system().to_datetime(Timestamp::now()));
    let mut all = load_publish_targets(state_path);
    if let Some(entry) = all.iter_mut().find(|t| t.id == target.id) {
        if res.ok {
            entry.last_published_at = Some(now_str);
            entry.last_url = if res.url.is_empty() {
                None
            } else {
                Some(res.url.clone())
            };
            entry.last_share_url.clone_from(&res.share_url);
            entry.last_status = "published".to_owned();
            entry.last_error = None;
        } else {
            entry.last_status = "failed".to_owned();
            entry.last_error.clone_from(&res.error);
        }
        let _ = save_publish_targets(state_path, &all);
    }

    Ok(res)
}

#[tauri::command]
pub async fn publish_run_target<R: Runtime>(
    app: AppHandle<R>,
    request: PublishTargetRunRequest,
) -> Result<PublishTargetRunResult, String> {
    let vault_root = {
        let state = app.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend
            .active_vault_path()
            .map(str::to_owned)
            .ok_or_else(|| "No vault is currently open".to_owned())?
    };
    let state_path = state_path_from_app(&app)?;
    let safe_id = validate_publish_target_id(&request.target_id)?;
    let targets = load_publish_targets(&state_path);
    let target = targets
        .into_iter()
        .find(|t| t.id == safe_id)
        .ok_or_else(|| format!("Publish target not found: {safe_id}"))?;
    validate_publish_target_request(&target)?;

    let handle = tauri::async_runtime::handle();
    let state_path_for_work = state_path.clone();

    tauri::async_runtime::spawn_blocking(move || {
        publish_target_blocking(
            &vault_root,
            &state_path_for_work,
            &target,
            &request,
            Some(handle),
        )
    })
    .await
    .map_err(|e| format!("Remote publish task failed: {e}"))?
}

fn unpublish_target_blocking(
    state_path: &Path,
    target: &PersistedPublishTarget,
    force: bool,
    handle: Option<tauri::async_runtime::RuntimeHandle>,
) -> Result<PublishTargetRunResult, String> {
    let manifest = load_target_manifest(state_path, &target.id);
    let (mut res, next_manifest, manifest_changed) = if target.kind == SavedPublishTargetKind::Git
        && target.host_kind != GitHostKind::Github
    {
        let handle = handle.ok_or_else(|| "Missing async runtime handle".to_owned())?;
        run_gitlab_or_forgejo_publish_blocking(
            target,
            &SiteBuild::default(),
            &manifest,
            true,
            handle,
        )?
    } else {
        let (pt, creds) = to_brulion_publish_target(target);
        let report =
            run_publisher_blocking(&pt, &creds, None, &manifest, "unpublish", force, handle)?;
        let err_msg = if !report.ok {
            Some(error_text(&report.error_code, &report.error))
        } else {
            None
        };
        (
            PublishTargetRunResult {
                ok: report.ok,
                target_id: target.id.clone(),
                url: String::new(),
                share_url: None,
                files_written: 0,
                uploaded: 0,
                updated: 0,
                deleted: report.deleted,
                unchanged: report.unchanged,
                conflicts: report.conflicts.len(),
                protected: false,
                excluded_count: 0,
                warnings: format_report_warnings(&report.warning_codes, &report.warning_details),
                error: err_msg,
            },
            report.manifest,
            report.manifest_changed,
        )
    };

    persist_target_manifest_if_changed(
        state_path,
        &target.id,
        &next_manifest,
        manifest_changed,
        &mut res,
    );

    if !res.ok && res.error.is_none() {
        res.error = Some("Unpublishing failed".to_owned());
    }

    let mut all = load_publish_targets(state_path);
    if let Some(entry) = all.iter_mut().find(|t| t.id == target.id) {
        if res.ok {
            entry.last_status = "never".to_owned();
            entry.last_url = None;
            entry.last_share_url = None;
            entry.last_error = None;
        } else {
            entry.last_status = "failed".to_owned();
            entry.last_error.clone_from(&res.error);
        }
        let _ = save_publish_targets(state_path, &all);
    }

    Ok(res)
}

#[tauri::command]
pub async fn publish_unpublish_target<R: Runtime>(
    app: AppHandle<R>,
    target_id: String,
    force: Option<bool>,
) -> Result<PublishTargetRunResult, String> {
    let safe_id = validate_publish_target_id(&target_id)?;
    let state_path = state_path_from_app(&app)?;
    let targets = load_publish_targets(&state_path);
    let target = targets
        .into_iter()
        .find(|t| t.id == safe_id)
        .ok_or_else(|| format!("Publish target not found: {safe_id}"))?;
    let handle = tauri::async_runtime::handle();
    let force_flag = force.unwrap_or(false);

    tauri::async_runtime::spawn_blocking(move || {
        unpublish_target_blocking(&state_path, &target, force_flag, Some(handle))
    })
    .await
    .map_err(|e| format!("Unpublish task failed: {e}"))?
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use brulion_publish::protect::PROTECT_FILE_MAGIC;

    use super::*;

    #[test]
    fn capabilities_lists_real_importers_and_exporters() {
        let caps = io_list_capabilities().expect("capabilities");

        let importer_ids: Vec<&str> = caps.importers.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(
            importer_ids.len(),
            19,
            "expected all 19 brulion-io importers"
        );
        for expected in [
            "obsidian",
            "logseq",
            "notion",
            "evernote",
            "keep",
            "onenote",
            "applenotes",
            "mstodo",
            "todoist",
            "joplin",
            "simplenote",
            "roam",
            "trilium",
            "bear",
            "airtable",
            "markdown",
            "html",
            "csv",
            "ics",
        ] {
            assert!(
                importer_ids.contains(&expected),
                "missing importer '{expected}'"
            );
        }
        for imp in &caps.importers {
            assert!(!imp.name.is_empty(), "importer {} has empty name", imp.id);
            assert!(
                !imp.description.is_empty(),
                "importer {} has empty description",
                imp.id
            );
            assert!(imp.accepts_file, "importer {} should accept files", imp.id);
        }

        let exporter_ids: Vec<&str> = caps.exporters.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(
            exporter_ids.len(),
            13,
            "expected 11 built-in + pdf + paper-html"
        );
        for expected in [
            "markdown-zip",
            "obsidian-zip",
            "logseq-zip",
            "html-site",
            "html-single",
            "pdf",
            "paper-html",
            "docx",
            "pandoc",
            "json",
            "ics",
            "opml",
            "tasks-csv",
        ] {
            assert!(
                exporter_ids.contains(&expected),
                "missing exporter '{expected}'"
            );
        }
        for exp in &caps.exporters {
            assert!(!exp.name.is_empty(), "exporter {} has empty name", exp.id);
            assert!(
                !exp.default_extension.is_empty(),
                "exporter {} has empty default_extension",
                exp.id
            );
        }
    }

    /// An imported day is no page beside the encrypted one: it is skipped, and a warning names it.
    #[test]
    fn an_import_makes_no_plain_page_beside_an_encrypted_day() {
        let tmp = tempfile::tempdir().unwrap();
        let vault = tmp.path().join("vault");
        let graph = tmp.path().join("graf");
        fs::create_dir_all(vault.join("journals")).unwrap();
        fs::write(vault.join("journals/2026-12-24.mdenc"), "{}").unwrap();
        for (file, text) in [
            ("logseq/config.edn", "{}"),
            ("journals/2026_12_24.md", "- tajne z Logseq\n"),
            ("journals/2026_12_23.md", "- jawne z Logseq\n"),
        ] {
            fs::create_dir_all(graph.join(file).parent().unwrap()).unwrap();
            fs::write(graph.join(file), text).unwrap();
        }
        for dry_run in [true, false] {
            let request = ImportRunRequest {
                importer_id: "logseq".to_owned(),
                source_path: graph.to_string_lossy().into_owned(),
                dry_run,
                ..ImportRunRequest::default()
            };
            let res = import_into_vault_blocking(&vault.to_string_lossy(), &request).unwrap();
            let warnings = res.warnings.join("\n");
            assert!(warnings.contains("journals/2026-12-24.mdenc"), "{warnings}");
            assert_eq!(res.imported_pages, 1);
            assert!(!vault.join("journals/2026-12-24.md").exists());
            assert_eq!(vault.join("journals/2026-12-23.md").exists(), !dry_run);
        }
    }

    #[test]
    fn import_markdown_folder_and_csv_into_vault() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("vault");
        let md_src = tmp.path().join("md-import");
        let csv_file = tmp.path().join("books.csv");

        fs::create_dir_all(vault_dir.join("Imported")).unwrap();
        fs::create_dir_all(md_src.join("Guides")).unwrap();

        // Pre-existing note in target folder must never be clobbered on import.
        let original_note = vault_dir.join("Imported").join("Alpha.md");
        fs::write(&original_note, "# Original Alpha\nDo not overwrite.\n").unwrap();

        // Source markdown folder with colliding note, nested note, and attachment.
        fs::write(
            md_src.join("Alpha.md"),
            "# Imported Alpha\nSee [[Guides/Beta]] and ![](photo.png).\n",
        )
        .unwrap();
        fs::write(
            md_src.join("Guides").join("Beta.md"),
            "# Beta Guide\nHello!\n",
        )
        .unwrap();
        fs::write(md_src.join("photo.png"), b"\x89PNG\r\n\x1a\nFAKEPNG").unwrap();

        let vault_str = vault_dir.to_string_lossy().into_owned();

        // Reject path traversal in targetFolder.
        let bad_target = ImportRunRequest {
            importer_id: "markdown".to_owned(),
            source_path: md_src.to_string_lossy().into_owned(),
            target_folder: Some("../escape".to_owned()),
            ..ImportRunRequest::default()
        };
        assert!(import_into_vault_blocking(&vault_str, &bad_target).is_err());

        // Dry-run preview must NOT write any files to disk.
        let dry_res = import_into_vault_blocking(
            &vault_str,
            &ImportRunRequest {
                importer_id: "markdown".to_owned(),
                source_path: md_src.to_string_lossy().into_owned(),
                target_folder: Some("Imported".to_owned()),
                dry_run: true,
                ..ImportRunRequest::default()
            },
        )
        .expect("dry-run markdown import succeeds");
        assert!(dry_res.dry_run);
        assert_eq!(dry_res.imported_pages, 2);
        assert!(!dry_res.sample_paths.is_empty());
        assert!(!vault_dir.join("Imported").join("Alpha 2.md").exists());

        // Real markdown folder import.
        let md_res = import_into_vault_blocking(
            &vault_str,
            &ImportRunRequest {
                importer_id: "markdown".to_owned(),
                source_path: md_src.to_string_lossy().into_owned(),
                target_folder: Some("Imported".to_owned()),
                ..ImportRunRequest::default()
            },
        )
        .expect("markdown import succeeds");
        assert_eq!(md_res.importer_id, "markdown");
        assert_eq!(md_res.target_folder, "Imported");
        assert_eq!(md_res.imported_pages, 2);
        assert!(md_res.imported_assets >= 1);
        assert_eq!(
            fs::read_to_string(&original_note).unwrap(),
            "# Original Alpha\nDo not overwrite.\n",
            "existing user note must remain intact"
        );
        assert!(
            vault_dir.join("Imported").join("Alpha 2.md").is_file(),
            "colliding note should be saved with collision suffix"
        );
        assert!(
            vault_dir
                .join("Imported")
                .join("Guides")
                .join("Beta.md")
                .is_file()
        );

        // Real CSV file import into a clean folder.
        fs::write(
            &csv_file,
            "Title,Author,Rating\nDune,Frank Herbert,5\nSolaris,Stanislaw Lem,5\n",
        )
        .unwrap();
        let csv_res = import_into_vault_blocking(
            &vault_str,
            &ImportRunRequest {
                importer_id: "csv".to_owned(),
                source_path: csv_file.to_string_lossy().into_owned(),
                target_folder: Some("Books".to_owned()),
                ..ImportRunRequest::default()
            },
        )
        .expect("csv import succeeds");
        assert_eq!(csv_res.importer_id, "csv");
        assert_eq!(csv_res.target_folder, "Books");
        assert!(
            csv_res.imported_pages >= 2,
            "expected at least 2 pages from CSV rows, got {}",
            csv_res.imported_pages
        );
    }

    #[test]
    fn export_vault_to_markdown_and_html_on_disk() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("MyNotebook");
        let export_dir = tmp.path().join("exports");
        fs::create_dir_all(vault_dir.join("Notes")).unwrap();
        fs::create_dir_all(vault_dir.join("assets")).unwrap();

        fs::write(
            vault_dir.join("Notes").join("Plan.md"),
            "# Project Plan\n- [ ] Ship Wave 7B #work\nSee [[Notes/Summary]]\n",
        )
        .unwrap();
        fs::write(
            vault_dir.join("Notes").join("Summary.md"),
            "# Summary\nEverything works offline.\n",
        )
        .unwrap();
        fs::write(vault_dir.join("assets").join("note.txt"), b"hello asset").unwrap();

        let vault_str = vault_dir.to_string_lossy().into_owned();
        let export_dir_str = export_dir.to_string_lossy().into_owned();

        // 1. Markdown ZIP export into directory.
        let md_zip = export_vault_blocking(
            &vault_str,
            &ExportRunRequest {
                exporter_id: "markdown-zip".to_owned(),
                destination_path: export_dir_str.clone(),
                page_ids: Vec::new(),
                ..ExportRunRequest::default()
            },
        )
        .expect("markdown-zip export");
        assert_eq!(md_zip.files_written, 1);
        assert!(md_zip.total_bytes > 0);
        let zip_bytes = fs::read(&md_zip.output_path).unwrap();
        assert!(zip_bytes.starts_with(b"PK\x03\x04"), "valid ZIP header");

        // 2. Single HTML document export to explicit file path (single page scope).
        let html_file = export_dir.join("single-plan.html");
        let html_single = export_vault_blocking(
            &vault_str,
            &ExportRunRequest {
                exporter_id: "html-single".to_owned(),
                destination_path: html_file.to_string_lossy().into_owned(),
                page_ids: vec!["Notes/Plan.md".to_owned()],
                ..ExportRunRequest::default()
            },
        )
        .expect("html-single export");
        assert_eq!(html_single.files_written, 1);
        assert!(html_single.total_bytes > 0);
        let html_text = fs::read_to_string(&html_file).unwrap();
        assert!(html_text.contains("Project Plan"));
        assert!(!html_text.contains("Everything works offline."));

        // 2b. Native PDF export with Letter size & TOC + BRL1 protected single HTML.
        let pdf_file = export_dir.join("plan.pdf");
        let pdf_res = export_vault_blocking(
            &vault_str,
            &ExportRunRequest {
                exporter_id: "pdf".to_owned(),
                destination_path: pdf_file.to_string_lossy().into_owned(),
                page_ids: vec!["Notes/Plan.md".to_owned()],
                paper_size: Some("letter".to_owned()),
                margin_mm: Some(15.0),
                include_toc: Some(true),
                page_numbers: Some(true),
                ..ExportRunRequest::default()
            },
        )
        .expect("native pdf export");
        assert_eq!(pdf_res.files_written, 1);
        let pdf_bytes = fs::read(&pdf_file).unwrap();
        assert!(pdf_bytes.starts_with(b"%PDF-1.4\n"));
        assert!(pdf_bytes.ends_with(b"%%EOF\n"));

        let protected_html_file = export_dir.join("locked.html");
        let _ = export_vault_blocking(
            &vault_str,
            &ExportRunRequest {
                exporter_id: "html-single".to_owned(),
                destination_path: protected_html_file.to_string_lossy().into_owned(),
                page_ids: vec!["Notes/Plan.md".to_owned()],
                password: Some("vault-export-pass".to_owned()),
                password_hint: Some("desk drawer".to_owned()),
                ..ExportRunRequest::default()
            },
        )
        .expect("protected html-single export");
        let locked_text = fs::read_to_string(&protected_html_file).unwrap();
        assert!(locked_text.contains("desk drawer"));
        assert!(!locked_text.contains("Ship Wave 7B"));

        // 3. Paper / Print HTML export.
        let paper = export_vault_blocking(
            &vault_str,
            &ExportRunRequest {
                exporter_id: "paper-html".to_owned(),
                destination_path: export_dir_str.clone(),
                page_ids: Vec::new(),
                ..ExportRunRequest::default()
            },
        )
        .expect("paper-html export");
        assert_eq!(paper.files_written, 1);
        let paper_text = fs::read_to_string(&paper.output_path).unwrap();
        assert!(paper_text.contains("@page"));
        assert!(paper_text.contains("Project Plan"));

        // 4. DOCX & Tasks CSV exports produce real non-empty files.
        let docx = export_vault_blocking(
            &vault_str,
            &ExportRunRequest {
                exporter_id: "docx".to_owned(),
                destination_path: export_dir_str.clone(),
                page_ids: Vec::new(),
                ..ExportRunRequest::default()
            },
        )
        .expect("docx export");
        assert_eq!(docx.files_written, 1);
        assert!(
            fs::read(&docx.output_path)
                .unwrap()
                .starts_with(b"PK\x03\x04")
        );

        let csv = export_vault_blocking(
            &vault_str,
            &ExportRunRequest {
                exporter_id: "tasks-csv".to_owned(),
                destination_path: export_dir_str,
                page_ids: Vec::new(),
                ..ExportRunRequest::default()
            },
        )
        .expect("tasks-csv export");
        assert_eq!(csv.files_written, 1);
        assert!(
            fs::read_to_string(&csv.output_path)
                .unwrap()
                .contains("Ship Wave 7B")
        );
    }

    #[test]
    fn publish_site_to_folder_public_and_password_protected() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("PublishVault");
        let public_dir = tmp.path().join("site-public");
        let protected_dir = tmp.path().join("site-protected");
        fs::create_dir_all(vault_dir.join("assets")).unwrap();

        fs::write(
            vault_dir.join("Public.md"),
            "---\ntags: [blog]\n---\n# Public Post\nVisible story.\n\n![[kot.png]]\n",
        )
        .unwrap();
        fs::write(
            vault_dir.join("Private.md"),
            "---\npublish: false\n---\n# Secret Draft\nPRIVATE_NEVER_PUBLISH_MARKER\n",
        )
        .unwrap();
        fs::write(
            vault_dir.join("Secret.mdenc"),
            b"ENCRYPTED_MDENC_PAYLOAD_NEVER_PUBLISH",
        )
        .unwrap();
        fs::write(
            vault_dir.join("assets").join("kot.png"),
            b"\x89PNG\r\n\x1a\nkot",
        )
        .unwrap();

        let vault_str = vault_dir.to_string_lossy().into_owned();

        // Preview dry-run excludes private + encrypted `.mdenc` files.
        let preview = publish_preview_blocking(
            &vault_str,
            &PublishRequest {
                scope: PublishScopeKind::Vault,
                page_id: None,
                tag: None,
                site_title: "My Digital Garden".to_owned(),
                include_attachments: true,
            },
        )
        .expect("publish preview");
        assert_eq!(preview.page_count, 1);
        assert_eq!(preview.asset_count, 1);
        assert!(preview.total_bytes > 0);
        assert!(
            preview.excluded_count >= 2,
            "expected private note and .mdenc excluded, got {}",
            preview.excluded_count
        );
        assert!(preview.sample_paths.iter().any(|p| p == "index.html"));
        assert!(
            !preview
                .sample_paths
                .iter()
                .any(|p| p.contains("Secret.mdenc") || p.contains("Private"))
        );

        // Public folder publish writes index.html + manifest and excludes private/.mdenc.
        let public_res = publish_to_folder_blocking(
            &vault_str,
            &PublishFolderRequest {
                destination_dir: public_dir.to_string_lossy().into_owned(),
                scope: PublishScopeKind::Vault,
                page_id: None,
                tag: None,
                site_title: "My Digital Garden".to_owned(),
                include_attachments: true,
                password: None,
                password_hint: None,
            },
        )
        .expect("public publish");
        assert!(!public_res.protected);
        assert!(public_res.files_written >= 3);
        assert!(public_res.excluded_count >= 2);
        assert!(public_dir.join("index.html").is_file());
        assert!(public_dir.join(PUBLISH_MANIFEST_FILE).is_file());
        assert!(!public_dir.join("Secret.mdenc").exists());
        assert!(!public_dir.join("Private.html").exists());

        // Password-protected folder publish emits PBKDF2/AES-GCM unlock HTML + BRL1 sealed asset.
        let protected_req = PublishFolderRequest {
            destination_dir: protected_dir.to_string_lossy().into_owned(),
            scope: PublishScopeKind::Vault,
            page_id: None,
            tag: None,
            site_title: "Private Garden".to_owned(),
            include_attachments: true,
            password: Some("super-secret-site-passphrase".to_owned()),
            password_hint: Some("Ask the author".to_owned()),
        };
        let debug_repr = format!("{protected_req:?}");
        assert!(!debug_repr.contains("super-secret-site-passphrase"));
        assert!(debug_repr.contains("has_password: true"));

        let protected_res =
            publish_to_folder_blocking(&vault_str, &protected_req).expect("protected publish");
        assert!(protected_res.protected);
        assert!(protected_res.files_written >= 3);
        assert!(protected_res.excluded_count >= 2);

        let index_html = fs::read_to_string(protected_dir.join("index.html")).unwrap();
        assert!(index_html.contains("brulion-unlock"));
        assert!(index_html.contains("brulion-sealed"));
        assert!(index_html.contains("\"iterations\":600000"));
        assert!(index_html.contains("Ask the author"));
        assert!(!index_html.contains("Visible story"));
        assert!(!index_html.contains("super-secret-site-passphrase"));

        // Verify sealed attachment file under `f/` begins with `BRL1` magic header.
        let sealed_dir = protected_dir.join("f");
        assert!(sealed_dir.is_dir(), "expected sealed files directory f/");
        let mut found_brl1 = false;
        for entry in fs::read_dir(&sealed_dir).unwrap().flatten() {
            let bytes = fs::read(entry.path()).unwrap();
            if bytes.starts_with(PROTECT_FILE_MAGIC) {
                found_brl1 = true;
            }
        }
        assert!(found_brl1, "expected at least one BRL1 sealed attachment");

        // Manifest must exist and must never contain the password.
        let manifest_text = fs::read_to_string(protected_dir.join(PUBLISH_MANIFEST_FILE)).unwrap();
        assert!(!manifest_text.contains("super-secret-site-passphrase"));
        assert!(!manifest_text.contains("Secret.mdenc"));

        // Publishing directly into the active vault is rejected.
        let overlap_req = PublishFolderRequest {
            destination_dir: vault_dir.join("public").to_string_lossy().into_owned(),
            ..protected_req
        };
        assert!(publish_to_folder_blocking(&vault_str, &overlap_req).is_err());
    }

    fn folder_request(dest: &Path, password: Option<&str>) -> PublishFolderRequest {
        PublishFolderRequest {
            destination_dir: dest.to_string_lossy().into_owned(),
            scope: PublishScopeKind::Vault,
            page_id: None,
            tag: None,
            site_title: "Ogród".to_owned(),
            include_attachments: true,
            password: password.map(str::to_owned),
            password_hint: None,
        }
    }

    /// Every regular file below `dir` (symbolic links not followed).
    fn files_below(dir: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(at) = stack.pop() {
            for entry in fs::read_dir(&at).unwrap().flatten() {
                let kind = entry.file_type().unwrap();
                if kind.is_dir() {
                    stack.push(entry.path());
                } else if kind.is_file() {
                    out.push(entry.path());
                }
            }
        }
        out
    }

    /// Writes a hand-made previous `.brulion-publish-manifest.json` listing `paths`.
    fn write_previous_manifest(dest: &Path, paths: &[&str]) {
        let mut manifest = PublishManifest::default();
        for path in paths {
            manifest.files.insert(
                (*path).to_owned(),
                ManifestFile {
                    sha256: "00".repeat(32),
                    size: 1,
                    remote: String::new(),
                },
            );
        }
        let json = to_json(
            &QtJsonValue::Object(manifest_to_json(&manifest)),
            JsonFormat::Indented,
        );
        fs::create_dir_all(dest).unwrap();
        fs::write(dest.join(PUBLISH_MANIFEST_FILE), json).unwrap();
    }

    #[test]
    fn publish_to_folder_removes_previous_publish_files_before_protected_republish() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("Notatnik");
        let site = tmp.path().join("strona");
        fs::create_dir_all(vault_dir.join("Projekty").join("Tajne")).unwrap();
        fs::write(
            vault_dir.join("Publiczne.md"),
            "# Publiczne\nWidoczna treść.\n",
        )
        .unwrap();
        fs::write(
            vault_dir.join("Prywatne ąćęłńóśźż.md"),
            "# Prywatne\nZażółć gęślą jaźń\n",
        )
        .unwrap();
        fs::write(
            vault_dir
                .join("Projekty")
                .join("Tajne")
                .join("Plan ąćęłńóśźż.md"),
            "# Plan\nZażółć gęślą jaźń — plan.\n",
        )
        .unwrap();
        let vault_str = vault_dir.to_string_lossy().into_owned();

        publish_to_folder_blocking(&vault_str, &folder_request(&site, None))
            .expect("public publish");
        let private_html = site.join("Prywatne ąćęłńóśźż.html");
        let nested_html = site
            .join("Projekty")
            .join("Tajne")
            .join("Plan ąćęłńóśźż.html");
        assert!(
            private_html.is_file(),
            "public publish wrote the private page"
        );
        assert!(
            nested_html.is_file(),
            "public publish wrote the nested page"
        );
        assert!(site.join("search-index.js").is_file());

        // Files the user put there themselves are not Brulion's to remove.
        let manual = site.join("notatka-ręczna.txt");
        let manual_bytes = "ręcznie — nie ruszać\r\n".as_bytes();
        fs::write(&manual, manual_bytes).unwrap();
        fs::create_dir_all(site.join("Ręczne")).unwrap();
        let manual_nested = site.join("Ręczne").join("druga ręczna.txt");
        fs::write(&manual_nested, b"zostaje").unwrap();

        fs::write(
            vault_dir.join("Prywatne ąćęłńóśźż.md"),
            "---\npublish: false\n---\n# Prywatne\nZażółć gęślą jaźń\n",
        )
        .unwrap();
        fs::remove_file(
            vault_dir
                .join("Projekty")
                .join("Tajne")
                .join("Plan ąćęłńóśźż.md"),
        )
        .unwrap();

        let res = publish_to_folder_blocking(&vault_str, &folder_request(&site, Some("hasło-ąę")))
            .expect("protected republish");
        assert!(res.protected);

        assert!(
            !private_html.exists(),
            "stale private page left beside the protected site"
        );
        assert!(
            !nested_html.exists(),
            "stale nested page left beside the protected site"
        );
        assert!(
            !site.join("search-index.js").exists(),
            "plaintext search index left"
        );
        assert!(
            !site.join("Projekty").join("Tajne").exists(),
            "empty folder not pruned"
        );
        assert!(
            !site.join("Projekty").exists(),
            "empty ancestor folder not pruned"
        );
        assert!(site.is_dir(), "the destination folder itself stays");
        assert_eq!(fs::read(&manual).unwrap(), manual_bytes);
        assert_eq!(fs::read(&manual_nested).unwrap(), b"zostaje");
        for file in files_below(&site) {
            let bytes = fs::read(&file).unwrap();
            let text = String::from_utf8_lossy(&bytes);
            assert!(
                !text.contains("Zażółć"),
                "plaintext private content in {}",
                file.display()
            );
        }
    }

    #[test]
    fn publish_to_folder_public_republish_removes_deleted_page_and_prunes_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("Notatnik");
        // Not there yet: a first publish makes it.
        let site = tmp.path().join("nowa").join("strona");
        fs::create_dir_all(vault_dir.join("Stare")).unwrap();
        fs::write(vault_dir.join("Zostaje.md"), "# Zostaje\n").unwrap();
        fs::write(
            vault_dir.join("Stare").join("Usunięta żółw.md"),
            "# Usunięta\n",
        )
        .unwrap();
        let vault_str = vault_dir.to_string_lossy().into_owned();

        publish_to_folder_blocking(&vault_str, &folder_request(&site, None)).expect("first");
        assert!(site.join("index.html").is_file());
        let gone = site.join("Stare").join("Usunięta żółw.html");
        assert!(gone.is_file());

        fs::remove_file(vault_dir.join("Stare").join("Usunięta żółw.md")).unwrap();
        publish_to_folder_blocking(&vault_str, &folder_request(&site, None)).expect("second");
        assert!(!gone.exists());
        assert!(!site.join("Stare").exists());
        assert!(site.join("Zostaje.html").is_file());
        assert!(site.join("index.html").is_file());
        let manifest = fs::read_to_string(site.join(PUBLISH_MANIFEST_FILE)).unwrap();
        assert!(!manifest.contains("Usunięta"));
    }

    #[test]
    fn publish_to_folder_corrupt_previous_manifest_removes_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("Notatnik");
        let site = tmp.path().join("strona");
        fs::create_dir_all(&vault_dir).unwrap();
        fs::create_dir_all(&site).unwrap();
        fs::write(vault_dir.join("Strona.md"), "# Strona\n").unwrap();
        fs::write(site.join("cudze.html"), b"cudze").unwrap();
        fs::write(
            site.join(PUBLISH_MANIFEST_FILE),
            b"{\"version\":1,\"files\":{\"cudze.html\":",
        )
        .unwrap();

        publish_to_folder_blocking(&vault_dir.to_string_lossy(), &folder_request(&site, None))
            .expect("publish over a corrupt manifest");
        assert_eq!(fs::read(site.join("cudze.html")).unwrap(), b"cudze");
        assert!(site.join("Strona.html").is_file());
    }

    #[test]
    fn publish_to_folder_cleanup_refuses_unsafe_paths_and_symlinks() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("Notatnik");
        let site = tmp.path().join("strona");
        let outside = tmp.path().join("poza");
        fs::create_dir_all(&vault_dir).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(vault_dir.join("Strona.md"), "# Strona\n").unwrap();
        let escape = tmp.path().join("escape.txt");
        fs::write(&escape, b"poza folderem").unwrap();
        let absolute = outside.join("absolutna.txt");
        fs::write(&absolute, b"absolutna").unwrap();
        let victim = outside.join("ofiara.html");
        fs::write(&victim, b"ofiara").unwrap();
        let hidden = site.join(".git").join("config");
        fs::create_dir_all(hidden.parent().unwrap()).unwrap();
        fs::write(&hidden, b"[core]").unwrap();

        let absolute_str = absolute.to_string_lossy().into_owned();
        let mut previous = vec![
            "../escape.txt",
            absolute_str.as_str(),
            ".git/config",
            "a/../../escape.txt",
        ];
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, site.join("link")).unwrap();
            std::os::unix::fs::symlink(&victim, site.join("plik.html")).unwrap();
            previous.extend(["link/ofiara.html", "plik.html"]);
        }
        write_previous_manifest(&site, &previous);

        publish_to_folder_blocking(&vault_dir.to_string_lossy(), &folder_request(&site, None))
            .expect("publish");
        assert_eq!(fs::read(&escape).unwrap(), b"poza folderem");
        assert_eq!(fs::read(&absolute).unwrap(), b"absolutna");
        assert_eq!(fs::read(&victim).unwrap(), b"ofiara");
        assert_eq!(fs::read(&hidden).unwrap(), b"[core]");
        #[cfg(unix)]
        {
            assert!(
                fs::symlink_metadata(site.join("link"))
                    .unwrap()
                    .file_type()
                    .is_symlink()
            );
            assert!(
                fs::symlink_metadata(site.join("plik.html"))
                    .unwrap()
                    .file_type()
                    .is_symlink()
            );
        }
        assert!(outside.is_dir());
        assert!(site.join("Strona.html").is_file());
    }

    #[test]
    fn manifest_target_id_rejects_path_traversal() {
        let dir = tempfile::tempdir().unwrap();
        let state_path = dir.path().join("shell-state.json");

        assert!(manifest_file_for_target(&state_path, "target-abc_123").is_ok());
        assert!(protect_salt_file_for_target(&state_path, "target-abc_123").is_ok());
        for bad in [
            "",
            "   ",
            ".",
            "..",
            "../shell-state",
            "a/b",
            "a\\b",
            "foo\0bar",
            "foo..bar",
            "C:evil",
            "bad\nid",
        ] {
            assert!(
                manifest_file_for_target(&state_path, bad).is_err(),
                "expected rejection for target_id={bad:?}"
            );
            assert!(
                protect_salt_file_for_target(&state_path, bad).is_err(),
                "expected salt path rejection for target_id={bad:?}"
            );
            assert!(
                save_target_manifest(&state_path, bad, &PublishManifest::default()).is_err(),
                "expected save rejection for target_id={bad:?}"
            );
        }
    }

    #[test]
    fn protected_saved_target_reuses_salt_for_incremental_publish_and_changes_on_new_password() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("Notatnik");
        let dest_dir = tmp.path().join("wydane");
        let state_path = tmp.path().join("config").join("shell-state.json");
        fs::create_dir_all(vault_dir.join("assets")).unwrap();
        fs::create_dir_all(state_path.parent().unwrap()).unwrap();
        fs::write(
            vault_dir.join("Notatka ąćęłńóśźż.md"),
            "# Notatka ąćęłńóśźż\nZażółć gęślą jaźń.\n\n![[obraz.png]]\n",
        )
        .unwrap();
        fs::write(
            vault_dir.join("assets").join("obraz.png"),
            b"\x89PNG\r\n\x1a\nobraz",
        )
        .unwrap();

        let target = PersistedPublishTarget {
            id: "t-protected-1".to_owned(),
            name: "Lokalny chroniony".to_owned(),
            kind: SavedPublishTargetKind::Local,
            local_path: dest_dir.to_string_lossy().into_owned(),
            ..PersistedPublishTarget::default()
        };
        save_publish_targets(&state_path, std::slice::from_ref(&target)).expect("save target");

        let vault_str = vault_dir.to_string_lossy().into_owned();
        let req_pw1 = PublishTargetRunRequest {
            target_id: target.id.clone(),
            scope: PublishScopeKind::Vault,
            page_id: None,
            tag: None,
            site_title: "Mój Brulion".to_owned(),
            include_attachments: true,
            password: Some("zażółć".to_owned()),
            password_hint: None,
            force: false,
        };

        // 1. First protected publish generates and persists the target's salt.
        let first = publish_target_blocking(&vault_str, &state_path, &target, &req_pw1, None)
            .expect("first protected publish");
        assert!(first.ok, "unexpected error: {:?}", first.error);
        assert!(first.protected);
        assert!(first.uploaded >= 3);
        let salt_file = protect_salt_file_for_target(&state_path, &target.id).unwrap();
        assert!(
            salt_file.is_file(),
            "persisted protect salt file must exist"
        );
        let saved_salt_b64 = load_target_protect_salt(&state_path, &target.id);
        assert!(
            decode_base64(&saved_salt_b64, Base64Mode::Strict)
                .is_some_and(|bytes| bytes.len() >= brulion_publish::protect::PROTECT_SALT_SIZE)
        );
        let first_manifest = load_target_manifest(&state_path, &target.id);
        let first_files: Vec<(String, String)> = first_manifest
            .files
            .iter()
            .map(|(p, f)| (p.clone(), f.sha256.clone()))
            .collect();
        assert!(first_files.iter().any(|(p, _)| p.starts_with("p/")));
        assert!(first_files.iter().any(|(p, _)| p.starts_with("f/")));

        // 2. Second publish with the same target and password must reuse the salt:
        //    identical paths and sha256, 0 uploaded, 0 deleted.
        let second = publish_target_blocking(&vault_str, &state_path, &target, &req_pw1, None)
            .expect("second protected publish");
        assert!(second.ok, "unexpected error: {:?}", second.error);
        assert!(second.protected);
        assert_eq!(second.uploaded, 0, "incremental publish re-uploaded files");
        assert_eq!(second.updated, 0, "incremental publish re-updated files");
        assert_eq!(second.deleted, 0, "incremental publish re-deleted files");
        assert_eq!(second.unchanged, first_files.len());
        assert_eq!(
            load_target_protect_salt(&state_path, &target.id),
            saved_salt_b64
        );
        let second_manifest = load_target_manifest(&state_path, &target.id);
        let second_files: Vec<(String, String)> = second_manifest
            .files
            .iter()
            .map(|(p, f)| (p.clone(), f.sha256.clone()))
            .collect();
        assert_eq!(second_files, first_files);

        // 3. Changing the password (with the same persisted salt) produces new HMAC paths.
        let req_pw2 = PublishTargetRunRequest {
            password: Some("inne-hasło-ąę".to_owned()),
            password_hint: Some("Podpowiedź ąę".to_owned()),
            ..req_pw1.clone()
        };
        let third = publish_target_blocking(&vault_str, &state_path, &target, &req_pw2, None)
            .expect("password change publish");
        assert!(third.ok, "unexpected error: {:?}", third.error);
        assert!(third.protected);
        assert!(third.uploaded > 0);
        assert!(third.deleted > 0);
        assert_eq!(
            load_target_protect_salt(&state_path, &target.id),
            saved_salt_b64
        );
        let third_manifest = load_target_manifest(&state_path, &target.id);
        let third_paths: HashSet<String> = third_manifest.files.keys().cloned().collect();
        let first_paths: HashSet<String> = first_files.iter().map(|(p, _)| p.clone()).collect();
        assert_ne!(
            third_paths
                .iter()
                .filter(|p| p.starts_with("p/"))
                .collect::<Vec<_>>(),
            first_paths
                .iter()
                .filter(|p| p.starts_with("p/"))
                .collect::<Vec<_>>(),
            "password change must yield new HMAC page paths"
        );
        assert_ne!(
            third_paths
                .iter()
                .filter(|p| p.starts_with("f/"))
                .collect::<Vec<_>>(),
            first_paths
                .iter()
                .filter(|p| p.starts_with("f/"))
                .collect::<Vec<_>>(),
            "password change must yield new HMAC asset paths"
        );

        // 4. Removing password protection publishes cleanly without leaking any password/salt.
        let req_plain = PublishTargetRunRequest {
            password: None,
            ..req_pw1
        };
        let plain = publish_target_blocking(&vault_str, &state_path, &target, &req_plain, None)
            .expect("unprotected publish");
        assert!(plain.ok, "unexpected error: {:?}", plain.error);
        assert!(!plain.protected);
        assert!(
            !salt_file.exists(),
            "protect salt file must be removed when protection is disabled"
        );
        assert!(dest_dir.join("Notatka ąćęłńóśźż.html").is_file());
        assert!(!dest_dir.join("p").exists());
        assert!(!dest_dir.join("f").exists());
        let state_text = fs::read_to_string(&state_path).unwrap();
        assert!(!state_text.contains("zażółć"));
        assert!(!state_text.contains("inne-hasło-ąę"));
        let salt_file_text = fs::read_to_string(&salt_file);
        assert!(salt_file_text.is_err());

        // 5. Corrupted persisted salt recovers cleanly with a valid new salt via ensure_protect_salt.
        fs::write(&salt_file, b"{\"version\":1,\"protectSalt\":\"too-short\"}").unwrap();
        let recovered = publish_target_blocking(&vault_str, &state_path, &target, &req_pw2, None)
            .expect("recovered protected publish");
        assert!(recovered.ok);
        assert!(recovered.protected);
        let recovered_salt = load_target_protect_salt(&state_path, &target.id);
        assert_ne!(recovered_salt, "too-short");
        assert!(
            decode_base64(&recovered_salt, Base64Mode::Strict)
                .is_some_and(|bytes| bytes.len() >= brulion_publish::protect::PROTECT_SALT_SIZE)
        );
        remove_target_protect_salt(&state_path, &target.id);
        assert!(!salt_file.exists());
    }

    #[test]
    fn protected_folder_publish_reuses_salt_and_hashes_across_runs() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("Notatnik");
        let dest_dir = tmp.path().join("folder-chroniony");
        fs::create_dir_all(vault_dir.join("assets")).unwrap();
        fs::write(
            vault_dir.join("Notatka ąćęłńóśźż.md"),
            "# Notatka ąćęłńóśźż\nZażółć gęślą jaźń.\n\n![[kot.png]]\n",
        )
        .unwrap();
        fs::write(
            vault_dir.join("assets").join("kot.png"),
            b"\x89PNG\r\n\x1a\nkot",
        )
        .unwrap();

        let vault_str = vault_dir.to_string_lossy().into_owned();
        let req1 = PublishFolderRequest {
            destination_dir: dest_dir.to_string_lossy().into_owned(),
            scope: PublishScopeKind::Vault,
            page_id: None,
            tag: None,
            site_title: "Ogród".to_owned(),
            include_attachments: true,
            password: Some("zażółć".to_owned()),
            password_hint: Some("Podpowiedź".to_owned()),
        };

        publish_to_folder_blocking(&vault_str, &req1).expect("first folder publish");
        let m1 = read_previous_folder_manifest(&dest_dir);
        let files1: Vec<(String, String)> = m1
            .files
            .iter()
            .map(|(p, f)| (p.clone(), f.sha256.clone()))
            .collect();

        publish_to_folder_blocking(&vault_str, &req1).expect("second folder publish");
        let m2 = read_previous_folder_manifest(&dest_dir);
        let files2: Vec<(String, String)> = m2
            .files
            .iter()
            .map(|(p, f)| (p.clone(), f.sha256.clone()))
            .collect();
        assert_eq!(
            files2, files1,
            "second protected folder publish must preserve paths and sha256"
        );

        let req2 = PublishFolderRequest {
            password: Some("inne-hasło".to_owned()),
            ..req1
        };
        publish_to_folder_blocking(&vault_str, &req2).expect("password change folder publish");
        let m3 = read_previous_folder_manifest(&dest_dir);
        let paths1: HashSet<&String> = m1.files.keys().collect();
        let paths3: HashSet<&String> = m3.files.keys().collect();
        assert_ne!(paths3, paths1);
    }

    #[test]
    fn saved_target_partial_publish_saves_manifest_so_private_page_is_deleted_next_run() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("Notatnik");
        let dest_dir = tmp.path().join("wydane");
        let state_path = tmp.path().join("config").join("shell-state.json");
        fs::create_dir_all(&vault_dir).unwrap();
        fs::create_dir_all(state_path.parent().unwrap()).unwrap();

        fs::write(
            vault_dir.join("Publiczna.md"),
            "# Publiczna\nWidoczna treść.\n",
        )
        .unwrap();
        fs::write(
            vault_dir.join("Szkic ąę.md"),
            "# Szkic ąę\nZażółć gęślą jaźń — szkic.\n",
        )
        .unwrap();
        fs::write(
            vault_dir.join("Zablokowana.md"),
            "# Zablokowana\nTa strona trafi na przeszkodę.\n",
        )
        .unwrap();

        // Block writing `Zablokowana.html` with a non-empty directory so FolderBackend fails
        // partway (`ok == false`) after writing `Szkic ąę.html`, `Publiczna.html`, `index.html`.
        let blocker = dest_dir.join("Zablokowana.html");
        fs::create_dir_all(&blocker).unwrap();
        fs::write(blocker.join("blokada.txt"), b"blokada").unwrap();

        let target = PersistedPublishTarget {
            id: "t-partial-pub".to_owned(),
            name: "Lokalny częściowy".to_owned(),
            kind: SavedPublishTargetKind::Local,
            local_path: dest_dir.to_string_lossy().into_owned(),
            ..PersistedPublishTarget::default()
        };
        save_publish_targets(&state_path, std::slice::from_ref(&target)).expect("save target");

        let vault_str = vault_dir.to_string_lossy().into_owned();
        let req = PublishTargetRunRequest {
            target_id: target.id.clone(),
            scope: PublishScopeKind::Vault,
            page_id: None,
            tag: None,
            site_title: "Mój Ogród".to_owned(),
            include_attachments: true,
            password: None,
            password_hint: None,
            force: false,
        };

        let first = publish_target_blocking(&vault_str, &state_path, &target, &req, None)
            .expect("partial publish returns report");
        assert!(!first.ok, "expected partial publish failure");
        assert!(first.error.is_some());
        assert!(first.uploaded >= 2);
        assert!(dest_dir.join("Szkic ąę.html").is_file());

        let partial_manifest = load_target_manifest(&state_path, &target.id);
        assert!(
            partial_manifest.files.contains_key("Szkic ąę.html"),
            "saved manifest must record already-written Polish page after partial failure"
        );
        assert!(partial_manifest.files.contains_key("Publiczna.html"));
        assert!(!partial_manifest.files.contains_key("Zablokowana.html"));

        let saved_targets = load_publish_targets(&state_path);
        assert_eq!(saved_targets[0].last_status, "failed");

        // Mark `Szkic ąę.md` private and clear the blocker; next publish must delete `Szkic ąę.html`.
        fs::write(
            vault_dir.join("Szkic ąę.md"),
            "---\npublish: false\n---\n# Szkic ąę\nZażółć gęślą jaźń — prywatne.\n",
        )
        .unwrap();
        fs::remove_dir_all(&blocker).unwrap();

        let second = publish_target_blocking(&vault_str, &state_path, &target, &req, None)
            .expect("second publish");
        assert!(second.ok, "unexpected error: {:?}", second.error);
        assert!(second.deleted >= 1);
        assert!(
            !dest_dir.join("Szkic ąę.html").exists(),
            "previously written private page must be deleted on subsequent publish"
        );
        assert!(dest_dir.join("Publiczna.html").is_file());
        assert!(dest_dir.join("Zablokowana.html").is_file());

        let final_manifest = load_target_manifest(&state_path, &target.id);
        assert!(!final_manifest.files.contains_key("Szkic ąę.html"));
        assert!(final_manifest.files.contains_key("Publiczna.html"));
        assert!(final_manifest.files.contains_key("Zablokowana.html"));
    }

    #[test]
    fn saved_target_partial_publish_followed_by_unpublish_removes_written_files() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("Notatnik");
        let dest_dir = tmp.path().join("wydane");
        let state_path = tmp.path().join("config").join("shell-state.json");
        fs::create_dir_all(&vault_dir).unwrap();
        fs::create_dir_all(state_path.parent().unwrap()).unwrap();

        fs::write(
            vault_dir.join("Szkic ąę.md"),
            "# Szkic ąę\nZażółć gęślą jaźń.\n",
        )
        .unwrap();
        fs::write(
            vault_dir.join("Zablokowana.md"),
            "# Zablokowana\nPrzeszkoda.\n",
        )
        .unwrap();

        let blocker = dest_dir.join("Zablokowana.html");
        fs::create_dir_all(&blocker).unwrap();
        fs::write(blocker.join("blokada.txt"), b"blokada").unwrap();

        let target = PersistedPublishTarget {
            id: "t-partial-then-unpub".to_owned(),
            name: "Lokalny do cofnięcia".to_owned(),
            kind: SavedPublishTargetKind::Local,
            local_path: dest_dir.to_string_lossy().into_owned(),
            ..PersistedPublishTarget::default()
        };
        save_publish_targets(&state_path, std::slice::from_ref(&target)).expect("save target");

        let vault_str = vault_dir.to_string_lossy().into_owned();
        let req = PublishTargetRunRequest {
            target_id: target.id.clone(),
            scope: PublishScopeKind::Vault,
            page_id: None,
            tag: None,
            site_title: "Mój Ogród".to_owned(),
            include_attachments: true,
            password: None,
            password_hint: None,
            force: false,
        };

        let first = publish_target_blocking(&vault_str, &state_path, &target, &req, None)
            .expect("partial publish");
        assert!(!first.ok);
        assert!(dest_dir.join("Szkic ąę.html").is_file());

        let unpub = unpublish_target_blocking(&state_path, &target, false, None)
            .expect("unpublish after partial publish");
        assert!(unpub.ok, "unexpected error: {:?}", unpub.error);
        assert!(unpub.deleted >= 2);
        assert!(
            !dest_dir.join("Szkic ąę.html").exists(),
            "unpublish must remove files written during the earlier partial publish"
        );
        assert!(
            blocker.join("blokada.txt").is_file(),
            "unrelated blocker directory must stay untouched"
        );
        assert!(
            load_target_manifest(&state_path, &target.id)
                .files
                .is_empty()
        );
    }

    #[test]
    fn saved_target_partial_unpublish_saves_manifest_and_retry_cleans_up() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("Notatnik");
        let dest_dir = tmp.path().join("wydane");
        let state_path = tmp.path().join("config").join("shell-state.json");
        fs::create_dir_all(&vault_dir).unwrap();
        fs::create_dir_all(state_path.parent().unwrap()).unwrap();

        fs::write(
            vault_dir.join("Szkic ąę.md"),
            "# Szkic ąę\nZażółć gęślą jaźń.\n",
        )
        .unwrap();
        fs::write(
            vault_dir.join("Zablokowana.md"),
            "# Zablokowana\nTreść do usunięcia.\n",
        )
        .unwrap();

        let target = PersistedPublishTarget {
            id: "t-partial-unpub".to_owned(),
            name: "Lokalny unpublish".to_owned(),
            kind: SavedPublishTargetKind::Local,
            local_path: dest_dir.to_string_lossy().into_owned(),
            ..PersistedPublishTarget::default()
        };
        save_publish_targets(&state_path, std::slice::from_ref(&target)).expect("save target");

        let vault_str = vault_dir.to_string_lossy().into_owned();
        let req = PublishTargetRunRequest {
            target_id: target.id.clone(),
            scope: PublishScopeKind::Vault,
            page_id: None,
            tag: None,
            site_title: "Mój Ogród".to_owned(),
            include_attachments: true,
            password: None,
            password_hint: None,
            force: false,
        };

        let pub_res = publish_target_blocking(&vault_str, &state_path, &target, &req, None)
            .expect("initial publish");
        assert!(pub_res.ok, "unexpected error: {:?}", pub_res.error);
        assert!(dest_dir.join("Szkic ąę.html").is_file());
        assert!(dest_dir.join("Zablokowana.html").is_file());

        // Block deletion of `Zablokowana.html` while keeping identical content hash so
        // `plan_unpublish` schedules `Delete` (not `Conflict`) and deletion fails partway.
        let blocked_file = dest_dir.join("Zablokowana.html");
        let blocked_bytes = fs::read(&blocked_file).unwrap();
        #[cfg(unix)]
        {
            let outside = tmp.path().join("zewnatrz");
            fs::create_dir_all(&outside).unwrap();
            let mirror = outside.join("Zablokowana.html");
            fs::write(&mirror, &blocked_bytes).unwrap();
            fs::remove_file(&blocked_file).unwrap();
            std::os::unix::fs::symlink(&mirror, &blocked_file).unwrap();
        }
        #[cfg(windows)]
        {
            let mut perms = fs::metadata(&blocked_file).unwrap().permissions();
            perms.set_readonly(true);
            fs::set_permissions(&blocked_file, perms).unwrap();
        }

        let first_unpub = unpublish_target_blocking(&state_path, &target, false, None)
            .expect("partial unpublish returns report");
        assert!(!first_unpub.ok, "expected partial unpublish failure");
        assert!(first_unpub.deleted >= 1);
        assert!(!dest_dir.join("Szkic ąę.html").exists());

        let partial_manifest = load_target_manifest(&state_path, &target.id);
        assert!(
            !partial_manifest.files.contains_key("Szkic ąę.html"),
            "saved manifest must drop files that were deleted during partial unpublish"
        );
        assert!(
            partial_manifest.files.contains_key("Zablokowana.html"),
            "saved manifest must keep files that failed to delete"
        );

        // Unblock `Zablokowana.html` and retry unpublish.
        #[cfg(unix)]
        {
            fs::remove_file(&blocked_file).unwrap();
            fs::write(&blocked_file, &blocked_bytes).unwrap();
        }
        #[cfg(windows)]
        {
            let mut perms = fs::metadata(&blocked_file).unwrap().permissions();
            perms.set_readonly(false);
            fs::set_permissions(&blocked_file, perms).unwrap();
        }

        let retry =
            unpublish_target_blocking(&state_path, &target, false, None).expect("retry unpublish");
        assert!(retry.ok, "unexpected error: {:?}", retry.error);
        assert_eq!(retry.deleted, 1);
        assert!(!blocked_file.exists());
        assert!(
            load_target_manifest(&state_path, &target.id)
                .files
                .is_empty(),
            "saved manifest must be empty after full unpublish"
        );
    }

    #[test]
    fn saved_target_failed_publish_without_manifest_change_preserves_existing_manifest() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("Notatnik");
        let dest_dir = tmp.path().join("wydane");
        let state_path = tmp.path().join("config").join("shell-state.json");
        fs::create_dir_all(&vault_dir).unwrap();
        fs::create_dir_all(state_path.parent().unwrap()).unwrap();

        fs::write(vault_dir.join("Szkic ąę.md"), "# Szkic ąę\nWersja 1.\n").unwrap();

        let target = PersistedPublishTarget {
            id: "t-no-clobber".to_owned(),
            name: "Lokalny konflikt".to_owned(),
            kind: SavedPublishTargetKind::Local,
            local_path: dest_dir.to_string_lossy().into_owned(),
            ..PersistedPublishTarget::default()
        };
        save_publish_targets(&state_path, std::slice::from_ref(&target)).expect("save target");

        let vault_str = vault_dir.to_string_lossy().into_owned();
        let req = PublishTargetRunRequest {
            target_id: target.id.clone(),
            scope: PublishScopeKind::Vault,
            page_id: None,
            tag: None,
            site_title: "Mój Ogród".to_owned(),
            include_attachments: true,
            password: None,
            password_hint: None,
            force: false,
        };

        let first = publish_target_blocking(&vault_str, &state_path, &target, &req, None)
            .expect("first publish");
        assert!(first.ok);
        let manifest_path = manifest_file_for_target(&state_path, &target.id).unwrap();
        let manifest_bytes_before = fs::read(&manifest_path).unwrap();

        // Externally modify published page + vault page -> pre-write conflict (`manifest_changed == false`).
        fs::write(dest_dir.join("Szkic ąę.html"), b"external edit").unwrap();
        fs::write(vault_dir.join("Szkic ąę.md"), "# Szkic ąę\nWersja 2.\n").unwrap();

        let conflict_res = publish_target_blocking(&vault_str, &state_path, &target, &req, None)
            .expect("conflict publish");
        assert!(!conflict_res.ok);
        assert!(conflict_res.conflicts >= 1);
        assert_eq!(
            fs::read(&manifest_path).unwrap(),
            manifest_bytes_before,
            "existing manifest must not be rewritten when manifest_changed is false"
        );
    }

    #[test]
    fn publish_to_folder_partial_write_saves_manifest_so_private_page_is_deleted_next_run() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("Notatnik");
        let dest_dir = tmp.path().join("folder-czesciowy");
        fs::create_dir_all(&vault_dir).unwrap();

        fs::write(
            vault_dir.join("A Szkic ąę.md"),
            "# A Szkic ąę\nZażółć gęślą jaźń.\n",
        )
        .unwrap();
        fs::write(
            vault_dir.join("Publiczna.md"),
            "# Publiczna\nWidoczna treść.\n",
        )
        .unwrap();
        fs::write(
            vault_dir.join("Ż Zablokowana.md"),
            "# Ż Zablokowana\nZablokowana ścieżka.\n",
        )
        .unwrap();

        // Block writing `Ż Zablokowana.html` with a non-empty directory after earlier files succeed.
        let blocker = dest_dir.join("Ż Zablokowana.html");
        fs::create_dir_all(&blocker).unwrap();
        fs::write(blocker.join("blokada.txt"), b"blokada").unwrap();

        let vault_str = vault_dir.to_string_lossy().into_owned();
        let err = publish_to_folder_blocking(&vault_str, &folder_request(&dest_dir, None))
            .expect_err("expected partial folder publish failure");
        assert!(!err.is_empty());
        assert!(dest_dir.join("A Szkic ąę.html").is_file());

        let partial_manifest = read_previous_folder_manifest(&dest_dir);
        assert!(
            partial_manifest.files.contains_key("A Szkic ąę.html"),
            "ad-hoc folder publish must save partial manifest for files already written"
        );

        // Mark `A Szkic ąę.md` private and clear blocker; next folder publish must delete it.
        fs::write(
            vault_dir.join("A Szkic ąę.md"),
            "---\npublish: false\n---\n# A Szkic ąę\nPrywatne.\n",
        )
        .unwrap();
        fs::remove_dir_all(&blocker).unwrap();

        publish_to_folder_blocking(&vault_str, &folder_request(&dest_dir, None))
            .expect("second folder publish");
        assert!(
            !dest_dir.join("A Szkic ąę.html").exists(),
            "previously written private page must be deleted on subsequent ad-hoc folder publish"
        );
        assert!(dest_dir.join("Publiczna.html").is_file());
        assert!(dest_dir.join("Ż Zablokowana.html").is_file());
    }

    #[test]
    fn saved_target_manifest_save_failure_reports_error_and_marks_not_ok() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_dir = tmp.path().join("Notatnik");
        let dest_dir = tmp.path().join("wydane");
        let state_path = tmp.path().join("config").join("shell-state.json");
        fs::create_dir_all(&vault_dir).unwrap();
        fs::create_dir_all(state_path.parent().unwrap()).unwrap();
        fs::write(vault_dir.join("Strona.md"), "# Strona\nTreść.\n").unwrap();

        let target = PersistedPublishTarget {
            id: "t-manifest-err".to_owned(),
            name: "Lokalny błąd manifestu".to_owned(),
            kind: SavedPublishTargetKind::Local,
            local_path: dest_dir.to_string_lossy().into_owned(),
            ..PersistedPublishTarget::default()
        };
        save_publish_targets(&state_path, std::slice::from_ref(&target)).expect("save target");

        // Block saving the target manifest by placing a non-empty directory at its path.
        let mf_path = manifest_file_for_target(&state_path, &target.id).unwrap();
        fs::create_dir_all(&mf_path).unwrap();
        fs::write(mf_path.join("blokada.txt"), b"blokada").unwrap();

        let vault_str = vault_dir.to_string_lossy().into_owned();
        let req = PublishTargetRunRequest {
            target_id: target.id.clone(),
            scope: PublishScopeKind::Vault,
            page_id: None,
            tag: None,
            site_title: "Mój Ogród".to_owned(),
            include_attachments: true,
            password: None,
            password_hint: None,
            force: false,
        };

        let res = publish_target_blocking(&vault_str, &state_path, &target, &req, None)
            .expect("publish returns report");
        assert!(
            !res.ok,
            "manifest persistence failure must not report ok == true"
        );
        assert!(
            res.error
                .as_deref()
                .is_some_and(|e| e.to_lowercase().contains("manifest")),
            "expected manifest save error, got {:?}",
            res.error
        );
    }

    #[test]
    fn saved_publish_target_git_token_is_bound_to_host_kind_and_api_origin() {
        let host_cases = [
            (
                GitHostKind::Github,
                "https://api.github.com",
                "https://API.GITHUB.COM:443/v3/",
                "http://api.github.com",
                "https://api.github.com:8443",
                "https://ghe.attacker.example/api/v3",
                GitHostKind::Gitlab,
            ),
            (
                GitHostKind::Gitlab,
                "https://gitlab.com",
                "https://GITLAB.COM:443/api/v4/",
                "http://gitlab.com",
                "https://gitlab.com:8443",
                "https://gitlab.attacker.example",
                GitHostKind::Forgejo,
            ),
            (
                GitHostKind::Forgejo,
                "https://codeberg.org",
                "https://CODEBERG.ORG:443/api/v1/",
                "http://codeberg.org",
                "https://codeberg.org:8443",
                "https://forgejo.attacker.example",
                GitHostKind::Github,
            ),
        ];

        for (
            host_kind,
            default_origin,
            same_origin_variant,
            scheme_changed,
            port_changed,
            host_changed,
            other_host_kind,
        ) in host_cases
        {
            let existing = PersistedPublishTarget {
                id: "t-git-1".to_owned(),
                name: "Publikacje żółć".to_owned(),
                kind: SavedPublishTargetKind::Git,
                host_kind,
                api_base: String::new(),
                owner: "jan".to_owned(),
                repo: "notatki".to_owned(),
                branch: "gh-pages".to_owned(),
                subpath: "docs".to_owned(),
                token: "sekretny-token-żółć-123".to_owned(),
                custom_url: "https://notatki.example.pl".to_owned(),
                last_published_at: Some("2026-12-17T10:00:00".to_owned()),
                last_status: "published".to_owned(),
                ..PersistedPublishTarget::default()
            };

            // Same default origin (explicit URL, uppercase host, default port, subpath) + metadata
            // edits keep the stored token in both save and test paths.
            for same_api_base in ["", default_origin, same_origin_variant] {
                let req = PublishTargetSaveRequest {
                    id: Some(" t-git-1 ".to_owned()),
                    name: "Publikacje żółć 2".to_owned(),
                    kind: SavedPublishTargetKind::Git,
                    host_kind,
                    api_base: same_api_base.to_owned(),
                    owner: "anna".to_owned(),
                    repo: "ogrod-cyfrowy".to_owned(),
                    branch: "pages".to_owned(),
                    subpath: "blog/wpisy".to_owned(),
                    token: None,
                    custom_url: "https://blog.example.pl".to_owned(),
                    ..PublishTargetSaveRequest::default()
                };
                let merged = merge_saved_publish_target(Some(&existing), existing.id.clone(), &req);
                assert_eq!(
                    merged.token, "sekretny-token-żółć-123",
                    "same origin ({host_kind:?}, {same_api_base:?}) must preserve token on save"
                );
                assert_eq!(merged.name, "Publikacje żółć 2");
                assert_eq!(merged.last_status, "published");

                let tested = resolve_publish_test_target(std::slice::from_ref(&existing), &req);
                assert_eq!(
                    tested.token, "sekretny-token-żółć-123",
                    "same origin ({host_kind:?}, {same_api_base:?}) must preserve token on test"
                );
            }

            // Changing scheme, port, or host clears the stored token when no replacement is given.
            for changed_api_base in [scheme_changed, port_changed, host_changed] {
                let req = PublishTargetSaveRequest {
                    id: Some(existing.id.clone()),
                    name: "Publikacje żółć".to_owned(),
                    kind: SavedPublishTargetKind::Git,
                    host_kind,
                    api_base: changed_api_base.to_owned(),
                    owner: "jan".to_owned(),
                    repo: "notatki".to_owned(),
                    token: None,
                    ..PublishTargetSaveRequest::default()
                };
                let merged = merge_saved_publish_target(Some(&existing), existing.id.clone(), &req);
                assert_eq!(
                    merged.token, "",
                    "changed origin ({host_kind:?} -> {changed_api_base:?}) must clear token on save"
                );
                let tested = resolve_publish_test_target(std::slice::from_ref(&existing), &req);
                assert_eq!(
                    tested.token, "",
                    "changed origin ({host_kind:?} -> {changed_api_base:?}) must omit token on test"
                );
            }

            // Switching host_kind drops the token even when api_base stays identical.
            let custom_existing = PersistedPublishTarget {
                api_base: "https://git.firma.pl/api/v1".to_owned(),
                ..existing.clone()
            };
            let switched_host_req = PublishTargetSaveRequest {
                id: Some(custom_existing.id.clone()),
                name: "Publikacje żółć".to_owned(),
                kind: SavedPublishTargetKind::Git,
                host_kind: other_host_kind,
                api_base: "https://git.firma.pl/api/v1".to_owned(),
                owner: "jan".to_owned(),
                repo: "notatki".to_owned(),
                token: Some("   ".to_owned()),
                ..PublishTargetSaveRequest::default()
            };
            assert_eq!(
                merge_saved_publish_target(
                    Some(&custom_existing),
                    custom_existing.id.clone(),
                    &switched_host_req
                )
                .token,
                "",
                "switching host_kind {host_kind:?} -> {other_host_kind:?} must clear token on save"
            );
            assert_eq!(
                resolve_publish_test_target(
                    std::slice::from_ref(&custom_existing),
                    &switched_host_req
                )
                .token,
                "",
                "switching host_kind {host_kind:?} -> {other_host_kind:?} must omit token on test"
            );

            // Clearing custom api_base back to blank default changes origin -> clears token.
            let back_to_default = PublishTargetSaveRequest {
                id: Some(custom_existing.id.clone()),
                kind: SavedPublishTargetKind::Git,
                host_kind,
                api_base: String::new(),
                owner: "jan".to_owned(),
                repo: "notatki".to_owned(),
                token: None,
                ..PublishTargetSaveRequest::default()
            };
            assert_eq!(
                merge_saved_publish_target(
                    Some(&custom_existing),
                    custom_existing.id.clone(),
                    &back_to_default
                )
                .token,
                ""
            );
            assert_eq!(
                resolve_publish_test_target(
                    std::slice::from_ref(&custom_existing),
                    &back_to_default
                )
                .token,
                ""
            );

            // Same custom origin with different path keeps token.
            let same_custom_path = PublishTargetSaveRequest {
                id: Some(custom_existing.id.clone()),
                kind: SavedPublishTargetKind::Git,
                host_kind,
                api_base: "https://GIT.FIRMA.PL:443/inny/katalog".to_owned(),
                owner: "jan".to_owned(),
                repo: "notatki".to_owned(),
                token: None,
                ..PublishTargetSaveRequest::default()
            };
            assert_eq!(
                merge_saved_publish_target(
                    Some(&custom_existing),
                    custom_existing.id.clone(),
                    &same_custom_path
                )
                .token,
                "sekretny-token-żółć-123"
            );
            assert_eq!(
                resolve_publish_test_target(
                    std::slice::from_ref(&custom_existing),
                    &same_custom_path
                )
                .token,
                "sekretny-token-żółć-123"
            );

            // Explicit replacement token on a new server is accepted and trimmed.
            let replaced_req = PublishTargetSaveRequest {
                id: Some(existing.id.clone()),
                kind: SavedPublishTargetKind::Git,
                host_kind: other_host_kind,
                api_base: host_changed.to_owned(),
                owner: "jan".to_owned(),
                repo: "notatki".to_owned(),
                token: Some("  nowy-token-ąćę  ".to_owned()),
                ..PublishTargetSaveRequest::default()
            };
            assert_eq!(
                merge_saved_publish_target(Some(&existing), existing.id.clone(), &replaced_req)
                    .token,
                "nowy-token-ąćę"
            );
            assert_eq!(
                resolve_publish_test_target(std::slice::from_ref(&existing), &replaced_req).token,
                "nowy-token-ąćę"
            );
        }
    }

    #[test]
    fn saved_publish_target_webdav_passwords_are_bound_to_dav_origin() {
        let existing = PersistedPublishTarget {
            id: "t-dav-1".to_owned(),
            name: "Publikacje żółć".to_owned(),
            kind: SavedPublishTargetKind::Webdav,
            dav_url: "https://chmura.example.org/remote.php/dav/files/jan/".to_owned(),
            remote_path: "Publiczne/Notatki".to_owned(),
            username: "jan_ąćę".to_owned(),
            password: " hasło-webdav-żółć ".to_owned(),
            nextcloud_share: true,
            share_password: " hasło-linku-ąę ".to_owned(),
            share_expiry: "2026-12-31".to_owned(),
            custom_url: "https://strona.example.org".to_owned(),
            ..PersistedPublishTarget::default()
        };

        // Same origin (case-insensitive host, default port, different path) + unrelated metadata
        // updates preserve both `password` and `share_password` verbatim.
        let same_origin_req = PublishTargetSaveRequest {
            id: Some(existing.id.clone()),
            name: "Publikacje żółć (nowa nazwa)".to_owned(),
            kind: SavedPublishTargetKind::Webdav,
            dav_url: "https://CHMURA.EXAMPLE.ORG:443/remote.php/dav/files/anna/blog".to_owned(),
            remote_path: "Blog/2026".to_owned(),
            username: "anna_łóś".to_owned(),
            password: None,
            nextcloud_share: false,
            share_password: Some(String::new()),
            share_expiry: "2027-01-15".to_owned(),
            custom_url: "https://nowa-strona.example.org".to_owned(),
            ..PublishTargetSaveRequest::default()
        };
        let merged =
            merge_saved_publish_target(Some(&existing), existing.id.clone(), &same_origin_req);
        assert_eq!(merged.password, " hasło-webdav-żółć ");
        assert_eq!(merged.share_password, " hasło-linku-ąę ");
        assert_eq!(merged.name, "Publikacje żółć (nowa nazwa)");

        let tested = resolve_publish_test_target(std::slice::from_ref(&existing), &same_origin_req);
        assert_eq!(tested.password, " hasło-webdav-żółć ");
        assert_eq!(tested.share_password, " hasło-linku-ąę ");

        // Scheme, host, or port changes must clear both `password` and `share_password` in save
        // and omit them in test.
        for changed_url in [
            "http://chmura.example.org/remote.php/dav/files/jan/",
            "https://chmura.example.org:8443/remote.php/dav/files/jan/",
            "https://zly-serwer.example.org/remote.php/dav/files/jan/",
        ] {
            let changed_req = PublishTargetSaveRequest {
                id: Some(existing.id.clone()),
                name: "Publikacje żółć".to_owned(),
                kind: SavedPublishTargetKind::Webdav,
                dav_url: changed_url.to_owned(),
                username: "jan_ąćę".to_owned(),
                password: None,
                nextcloud_share: true,
                share_password: None,
                ..PublishTargetSaveRequest::default()
            };
            let merged_changed =
                merge_saved_publish_target(Some(&existing), existing.id.clone(), &changed_req);
            assert_eq!(
                merged_changed.password, "",
                "changed dav_url {changed_url:?} must clear password on save"
            );
            assert_eq!(
                merged_changed.share_password, "",
                "changed dav_url {changed_url:?} must clear share_password on save"
            );

            let tested_changed =
                resolve_publish_test_target(std::slice::from_ref(&existing), &changed_req);
            assert_eq!(
                tested_changed.password, "",
                "changed dav_url {changed_url:?} must omit password on test"
            );
            assert_eq!(
                tested_changed.share_password, "",
                "changed dav_url {changed_url:?} must omit share_password on test"
            );
        }

        // Supplying only a replacement `password` on a new origin keeps the new `password` while
        // clearing the old `share_password`.
        let partial_replace = PublishTargetSaveRequest {
            id: Some(existing.id.clone()),
            kind: SavedPublishTargetKind::Webdav,
            dav_url: "https://nowa-chmura.example.org/dav".to_owned(),
            password: Some("nowe-hasło-żółć".to_owned()),
            share_password: None,
            ..PublishTargetSaveRequest::default()
        };
        let merged_partial =
            merge_saved_publish_target(Some(&existing), existing.id.clone(), &partial_replace);
        assert_eq!(merged_partial.password, "nowe-hasło-żółć");
        assert_eq!(merged_partial.share_password, "");
        let tested_partial =
            resolve_publish_test_target(std::slice::from_ref(&existing), &partial_replace);
        assert_eq!(tested_partial.password, "nowe-hasło-żółć");
        assert_eq!(tested_partial.share_password, "");
    }

    #[test]
    fn saved_publish_target_kind_switches_clear_unrelated_secrets() {
        let git_existing = PersistedPublishTarget {
            id: "t-switch".to_owned(),
            name: "Publikacje żółć".to_owned(),
            kind: SavedPublishTargetKind::Git,
            host_kind: GitHostKind::Gitlab,
            api_base: "https://shared.example.org".to_owned(),
            owner: "jan".to_owned(),
            repo: "notatki".to_owned(),
            token: "git-secret-żółć".to_owned(),
            ..PersistedPublishTarget::default()
        };
        let dav_existing = PersistedPublishTarget {
            id: "t-switch".to_owned(),
            name: "Publikacje żółć".to_owned(),
            kind: SavedPublishTargetKind::Webdav,
            dav_url: "https://shared.example.org/dav".to_owned(),
            password: "dav-secret-żółć".to_owned(),
            share_password: "share-secret-żółć".to_owned(),
            ..PersistedPublishTarget::default()
        };
        let local_existing = PersistedPublishTarget {
            id: "t-switch".to_owned(),
            name: "Publikacje żółć".to_owned(),
            kind: SavedPublishTargetKind::Local,
            local_path: "/tmp/publikacje".to_owned(),
            // Corrupted legacy/stray secrets on a Local target must never leak on switch.
            api_base: "https://shared.example.org".to_owned(),
            dav_url: "https://shared.example.org/dav".to_owned(),
            token: "stray-git-token".to_owned(),
            password: "stray-dav-password".to_owned(),
            share_password: "stray-share-password".to_owned(),
            ..PersistedPublishTarget::default()
        };

        // Git -> Webdav (same origin URL) and Git -> Local drop Git token.
        let git_to_dav = PublishTargetSaveRequest {
            id: Some("t-switch".to_owned()),
            kind: SavedPublishTargetKind::Webdav,
            dav_url: "https://shared.example.org/dav".to_owned(),
            ..PublishTargetSaveRequest::default()
        };
        for resolved in [
            merge_saved_publish_target(Some(&git_existing), "t-switch".to_owned(), &git_to_dav),
            resolve_publish_test_target(std::slice::from_ref(&git_existing), &git_to_dav),
        ] {
            assert_eq!(resolved.token, "");
            assert_eq!(resolved.password, "");
            assert_eq!(resolved.share_password, "");
        }

        let git_to_local = PublishTargetSaveRequest {
            id: Some("t-switch".to_owned()),
            kind: SavedPublishTargetKind::Local,
            local_path: "/tmp/publikacje".to_owned(),
            ..PublishTargetSaveRequest::default()
        };
        for resolved in [
            merge_saved_publish_target(Some(&git_existing), "t-switch".to_owned(), &git_to_local),
            resolve_publish_test_target(std::slice::from_ref(&git_existing), &git_to_local),
        ] {
            assert_eq!(resolved.token, "");
            assert_eq!(resolved.password, "");
            assert_eq!(resolved.share_password, "");
        }

        // Webdav -> Git (same origin URL) and Webdav -> Local drop WebDAV passwords.
        let dav_to_git = PublishTargetSaveRequest {
            id: Some("t-switch".to_owned()),
            kind: SavedPublishTargetKind::Git,
            host_kind: GitHostKind::Gitlab,
            api_base: "https://shared.example.org".to_owned(),
            owner: "jan".to_owned(),
            repo: "notatki".to_owned(),
            ..PublishTargetSaveRequest::default()
        };
        for resolved in [
            merge_saved_publish_target(Some(&dav_existing), "t-switch".to_owned(), &dav_to_git),
            resolve_publish_test_target(std::slice::from_ref(&dav_existing), &dav_to_git),
        ] {
            assert_eq!(resolved.token, "");
            assert_eq!(resolved.password, "");
            assert_eq!(resolved.share_password, "");
        }

        let dav_to_local = PublishTargetSaveRequest {
            id: Some("t-switch".to_owned()),
            kind: SavedPublishTargetKind::Local,
            local_path: "/tmp/publikacje".to_owned(),
            ..PublishTargetSaveRequest::default()
        };
        for resolved in [
            merge_saved_publish_target(Some(&dav_existing), "t-switch".to_owned(), &dav_to_local),
            resolve_publish_test_target(std::slice::from_ref(&dav_existing), &dav_to_local),
        ] {
            assert_eq!(resolved.token, "");
            assert_eq!(resolved.password, "");
            assert_eq!(resolved.share_password, "");
        }

        // Local -> Git and Local -> Webdav never inherit stray secrets.
        for resolved in [
            merge_saved_publish_target(Some(&local_existing), "t-switch".to_owned(), &dav_to_git),
            resolve_publish_test_target(std::slice::from_ref(&local_existing), &dav_to_git),
        ] {
            assert_eq!(resolved.token, "");
            assert_eq!(resolved.password, "");
            assert_eq!(resolved.share_password, "");
        }
        for resolved in [
            merge_saved_publish_target(Some(&local_existing), "t-switch".to_owned(), &git_to_dav),
            resolve_publish_test_target(std::slice::from_ref(&local_existing), &git_to_dav),
        ] {
            assert_eq!(resolved.token, "");
            assert_eq!(resolved.password, "");
            assert_eq!(resolved.share_password, "");
        }

        // Incoming secrets for a non-matching kind are never stored or forwarded.
        let local_with_stray_secrets = PublishTargetSaveRequest {
            id: Some("t-switch".to_owned()),
            kind: SavedPublishTargetKind::Local,
            local_path: "/tmp/publikacje".to_owned(),
            token: Some("stray-token".to_owned()),
            password: Some("stray-password".to_owned()),
            share_password: Some("stray-share".to_owned()),
            ..PublishTargetSaveRequest::default()
        };
        for resolved in [
            merge_saved_publish_target(
                Some(&git_existing),
                "t-switch".to_owned(),
                &local_with_stray_secrets,
            ),
            resolve_publish_test_target(
                std::slice::from_ref(&git_existing),
                &local_with_stray_secrets,
            ),
        ] {
            assert_eq!(resolved.token, "");
            assert_eq!(resolved.password, "");
            assert_eq!(resolved.share_password, "");
        }
    }

    #[test]
    fn saved_publish_target_malformed_or_non_http_urls_fail_closed() {
        let bad_urls = [
            "nie adres",
            "cloud.example.org",
            "file:///etc/passwd",
            "ftp://cloud.example.org/dav",
            "javascript:alert(1)",
            "https://",
            "http://bad host/path",
        ];

        for bad in bad_urls {
            let bad_git = PersistedPublishTarget {
                id: "t-bad-git".to_owned(),
                kind: SavedPublishTargetKind::Git,
                host_kind: GitHostKind::Gitlab,
                api_base: bad.to_owned(),
                owner: "jan".to_owned(),
                repo: "notatki".to_owned(),
                token: "wyciek-tokena-żółć".to_owned(),
                ..PersistedPublishTarget::default()
            };
            let same_bad_git = PublishTargetSaveRequest {
                id: Some(bad_git.id.clone()),
                kind: SavedPublishTargetKind::Git,
                host_kind: GitHostKind::Gitlab,
                api_base: bad.to_owned(),
                owner: "jan".to_owned(),
                repo: "notatki".to_owned(),
                token: None,
                ..PublishTargetSaveRequest::default()
            };
            assert_eq!(
                merge_saved_publish_target(Some(&bad_git), bad_git.id.clone(), &same_bad_git).token,
                "",
                "malformed Git api_base {bad:?} must fail closed on save"
            );
            assert_eq!(
                resolve_publish_test_target(std::slice::from_ref(&bad_git), &same_bad_git).token,
                "",
                "malformed Git api_base {bad:?} must fail closed on test"
            );
            assert!(
                validate_publish_target_request(&bad_git).is_err(),
                "validate_publish_target_request must reject malformed Git api_base {bad:?}"
            );
        }

        for bad in std::iter::once("").chain(bad_urls) {
            let bad_dav = PersistedPublishTarget {
                id: "t-bad-dav".to_owned(),
                kind: SavedPublishTargetKind::Webdav,
                dav_url: bad.to_owned(),
                username: "jan".to_owned(),
                password: "wyciek-hasła-żółć".to_owned(),
                share_password: "wyciek-share-żółć".to_owned(),
                ..PersistedPublishTarget::default()
            };
            let same_bad_dav = PublishTargetSaveRequest {
                id: Some(bad_dav.id.clone()),
                kind: SavedPublishTargetKind::Webdav,
                dav_url: bad.to_owned(),
                username: "jan".to_owned(),
                password: None,
                share_password: None,
                ..PublishTargetSaveRequest::default()
            };
            let merged =
                merge_saved_publish_target(Some(&bad_dav), bad_dav.id.clone(), &same_bad_dav);
            assert_eq!(
                merged.password, "",
                "malformed WebDAV url {bad:?} must fail closed for password on save"
            );
            assert_eq!(
                merged.share_password, "",
                "malformed WebDAV url {bad:?} must fail closed for share_password on save"
            );
            let tested = resolve_publish_test_target(std::slice::from_ref(&bad_dav), &same_bad_dav);
            assert_eq!(
                tested.password, "",
                "malformed WebDAV url {bad:?} must fail closed for password on test"
            );
            assert_eq!(
                tested.share_password, "",
                "malformed WebDAV url {bad:?} must fail closed for share_password on test"
            );
            assert!(
                validate_publish_target_request(&bad_dav).is_err(),
                "validate_publish_target_request must reject malformed WebDAV url {bad:?}"
            );
        }

        // Empty or blank request.id must never match a target with empty id.
        let empty_id_target = PersistedPublishTarget {
            id: String::new(),
            kind: SavedPublishTargetKind::Webdav,
            dav_url: "https://chmura.example.org/dav".to_owned(),
            password: "nie-do-wycieku".to_owned(),
            share_password: "nie-do-wycieku-share".to_owned(),
            ..PersistedPublishTarget::default()
        };
        let blank_id_req = PublishTargetSaveRequest {
            id: Some("   ".to_owned()),
            kind: SavedPublishTargetKind::Webdav,
            dav_url: "https://chmura.example.org/dav".to_owned(),
            ..PublishTargetSaveRequest::default()
        };
        let tested_blank =
            resolve_publish_test_target(std::slice::from_ref(&empty_id_target), &blank_id_req);
        assert_eq!(tested_blank.id, "test");
        assert_eq!(tested_blank.password, "");
        assert_eq!(tested_blank.share_password, "");
    }
}
