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

use std::collections::HashSet;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use brulion_app_shell::{ShellEvent, VaultChangeReason};
use brulion_crypto::{encode_base64, sha256_hex};
use brulion_index::{Links, VaultIndex, reads_text};
use brulion_io::exportdocx::paper_file_name;
use brulion_io::exporter::{
    ExportInput, ExportResult, ExportedFile, Exporter, ExporterRegistry, HtmlSiteOptions,
    prepare_export_input, run_export,
};
use brulion_io::exporters::{builtin_exporters, html_site_files};
use brulion_io::files::{FileEntry, InputFile};
use brulion_io::importer::{
    ExistsFn, ImportOptions, append_imported, is_allowed_config_import_path, run_import,
};
use brulion_io::importers::builtin_registry;
use brulion_io::importutil::path_key;
use brulion_io::paperdoc::{PAPER_STYLE_SHEET, PaperDocument, paper_layout};
use brulion_io::papersize::{PaperSize, paper_size_from_id};
use brulion_io::staging::is_staged_kind;
use brulion_notebook::dialect_config;
use brulion_publish::manifest::{ManifestFile, PublishManifest, manifest_to_json};
use brulion_publish::messages::published_footer;
use brulion_publish::protect::{PROTECT_ITERATIONS, SiteProtection, lock_texts, protect_site};
use brulion_publish::selection::{
    ItemKind, PublishItem, PublishScope, is_encrypted_file, is_hidden_path, select_files,
    strip_encrypted,
};
use brulion_publish::site::{SiteInput, build_site, files_to_read};
use brulion_publish::target::{PublishTarget, SiteContent, TargetKind, identity, local_time};
use brulion_qt::from_utf8;
use brulion_qtjson::{JsonFormat, Value as QtJsonValue, to_json};
use brulion_util::paths as vault_paths;
use brulion_vault::{StdFs, SystemClock, Vault, VaultClock, VaultFs};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use walkdir::WalkDir;

use crate::backend::AppBackend;
use crate::paths::{
    SKIPPED_DIRS, TEMP_PREFIX, io_err, normalize_rel, normalize_root_str, rel_from_abs,
    resolve_entry, validate_root,
};
use crate::rpc::SHELL_EVENT;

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
}

/// Result payload returned by `io_run_import`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportRunResult {
    pub importer_id: String,
    pub imported_pages: usize,
    pub imported_assets: usize,
    #[serde(default)]
    pub imported_config_files: usize,
    pub skipped: usize,
    pub warnings: Vec<String>,
    pub target_folder: String,
}

/// Request payload for `io_run_export`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportRunRequest {
    pub exporter_id: String,
    pub destination_path: String,
    #[serde(default)]
    pub page_ids: Vec<String>,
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

/// Returns all built-in `brulion-io` exporters plus the print-ready `paper-html` exporter
/// backed by [`brulion_io::paperdoc::PaperDocument`].
fn all_exporters() -> ExporterRegistry {
    let mut registry = builtin_exporters();
    registry.register_after(Box::new(PaperHtmlExporter), "html-single");
    registry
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

/// Runs a real `brulion-io` import from `request.source_path` into `vault_root`.
pub fn import_into_vault_blocking(
    vault_root: &str,
    request: &ImportRunRequest,
) -> Result<ImportRunResult, String> {
    let importer_id = request.importer_id.trim();
    if importer_id.is_empty() {
        return Err("Importer ID is required".to_owned());
    }
    let registry = builtin_registry();
    let importer = registry
        .by_id(importer_id)
        .ok_or_else(|| format!("Unknown importer: {importer_id}"))?;

    let source_path = validate_external_path(&request.source_path, "Source path")?;
    let target_folder = validate_target_folder(request.target_folder.as_deref())?;

    let (vault, vault_path, vault_root_norm) = open_native_vault(vault_root)?;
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

    let mut warnings: Vec<String> = Vec::new();
    let (inputs, mut skipped) = collect_import_inputs(&source_path, &mut warnings)?;
    if inputs.is_empty() {
        return Err(format!(
            "No importable files found at {}",
            source_path.display()
        ));
    }

    let now = TimeZone::system().to_datetime(Timestamp::now());
    let options = ImportOptions {
        target_folder: target_folder.clone(),
        config: vault.config().clone(),
        attachment_subfolder: String::new(),
        time_zone: TimeZone::system(),
        exists: Some(exists_fn),
        now: Some(now),
        ..ImportOptions::default()
    };

    let import_res = run_import(importer, &inputs, &options);
    warnings.extend(import_res.warnings);

    let mut imported_pages = 0usize;
    let mut imported_assets = 0usize;
    let mut imported_config_files = 0usize;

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

        let (final_abs, final_rel) = if file.append {
            (resolved.abs, resolved.rel)
        } else {
            next_non_colliding_path(&vault_root_norm, &resolved.rel)?
        };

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

        if vault_paths::is_markdown(&final_rel) {
            imported_pages += 1;
        } else {
            imported_assets += 1;
        }
    }

    // Persist validated allowlisted configuration/metadata files (e.g. `.brulion/bookmarks.json`,
    // `.brulion/types.json`, `.brulion/graph.json`, `.brulion/snippets/*.css`) imported from
    // Obsidian vaults.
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
        ensure_parent_within_canonical(&resolved.abs, &canonical_vault)?;
        write_bytes_atomic(&resolved.abs, &cfg.data)?;
        imported_config_files += 1;
    }

    Ok(ImportRunResult {
        importer_id: importer_id.to_owned(),
        imported_pages,
        imported_assets,
        imported_config_files,
        skipped,
        warnings,
        target_folder,
    })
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
    let registry = all_exporters();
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
        ..ExportInput::default()
    };

    let export_res = run_export(exporter, &export_input);
    warnings.extend(export_res.warnings);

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
        salt: Vec::new(),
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

    let output_entries: Vec<(String, Vec<u8>, String)> = if let Some(pw) = password {
        let hint = request
            .password_hint
            .as_deref()
            .map(str::trim)
            .filter(|h| !h.is_empty());
        if hint.is_some() {
            let protected_files = build_protected_entries_with_hint(
                &prepared.site_input,
                pw,
                hint,
                &mut prepared.excluded_paths,
            )?;
            protected_files
                .into_iter()
                .map(|f| {
                    let digest = sha256_hex(&f.data);
                    (f.path, f.data, digest)
                })
                .collect()
        } else {
            let mut protected_input = prepared.site_input.clone();
            protected_input.protect = true;
            protected_input.protection = SiteProtection {
                password: pw.to_owned(),
                salt: Vec::new(),
                iterations: PROTECT_ITERATIONS,
                random: None,
            };
            let build = build_site(&protected_input);
            if !build.error_code.is_empty() {
                return Err(format!(
                    "Failed to password-protect site: {}",
                    build.error_code
                ));
            }
            for enc in &build.encrypted_pages {
                prepared.excluded_paths.insert(enc.clone());
            }
            build
                .files
                .into_iter()
                .map(|f| (f.path, f.data, f.sha256))
                .collect()
        }
    } else {
        let build = build_site(&prepared.site_input);
        for enc in &build.encrypted_pages {
            prepared.excluded_paths.insert(enc.clone());
        }
        build
            .files
            .into_iter()
            .map(|f| (f.path, f.data, f.sha256))
            .collect()
    };

    fs::create_dir_all(&dest_path).map_err(|e| io_err(&e, &dest_path.to_string_lossy()))?;
    let canonical_dest =
        fs::canonicalize(&dest_path).map_err(|e| io_err(&e, &dest_path.to_string_lossy()))?;
    let dest_norm = normalize_root_str(&dest_path.to_string_lossy());

    let mut manifest = PublishManifest {
        identity: identity(&PublishTarget {
            kind: TargetKind::Folder,
            path: dest_norm.clone(),
            ..PublishTarget::default()
        }),
        published_at: Some(local_time(prepared.now)),
        url: format!("{dest_norm}/index.html"),
        ..PublishManifest::default()
    };

    let mut files_written = 0usize;
    let mut total_bytes = 0u64;
    let mut seen: HashSet<String> = HashSet::new();

    for (rel_path, data, sha256) in output_entries {
        let resolved = resolve_entry(&dest_norm, &rel_path)?;
        if !seen.insert(resolved.rel.clone()) {
            continue;
        }
        ensure_parent_within_canonical(&resolved.abs, &canonical_dest)?;
        write_bytes_atomic(&resolved.abs, &data)?;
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

    let manifest_resolved = resolve_entry(&dest_norm, PUBLISH_MANIFEST_FILE)?;
    ensure_parent_within_canonical(&manifest_resolved.abs, &canonical_dest)?;
    let manifest_json = to_json(
        &QtJsonValue::Object(manifest_to_json(&manifest)),
        JsonFormat::Indented,
    );
    write_bytes_atomic(&manifest_resolved.abs, manifest_json.as_bytes())?;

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

    let vault_for_work = vault_root.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        import_into_vault_blocking(&vault_for_work, &request)
    })
    .await
    .map_err(|e| format!("Import worker task failed: {e}"))??;

    let app_for_refresh = app.clone();
    let vault_for_refresh = vault_root;
    let events = tauri::async_runtime::spawn_blocking(move || {
        let state = app_for_refresh.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend.on_external_change(&vault_for_refresh);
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

    Ok(result)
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
        assert_eq!(exporter_ids.len(), 12, "expected 11 built-in + paper-html");
        for expected in [
            "markdown-zip",
            "obsidian-zip",
            "logseq-zip",
            "html-site",
            "html-single",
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
        };
        assert!(import_into_vault_blocking(&vault_str, &bad_target).is_err());

        // Real markdown folder import.
        let md_res = import_into_vault_blocking(
            &vault_str,
            &ImportRunRequest {
                importer_id: "markdown".to_owned(),
                source_path: md_src.to_string_lossy().into_owned(),
                target_folder: Some("Imported".to_owned()),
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
            },
        )
        .expect("html-single export");
        assert_eq!(html_single.files_written, 1);
        assert!(html_single.total_bytes > 0);
        let html_text = fs::read_to_string(&html_file).unwrap();
        assert!(html_text.contains("Project Plan"));
        assert!(!html_text.contains("Everything works offline."));

        // 3. Paper / Print HTML export.
        let paper = export_vault_blocking(
            &vault_str,
            &ExportRunRequest {
                exporter_id: "paper-html".to_owned(),
                destination_path: export_dir_str.clone(),
                page_ids: Vec::new(),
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
}
