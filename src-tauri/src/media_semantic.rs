//! Wave 12C native commands for PDF Outline & Annotations (`brulion-pdfoutline`), Audio/Video
//! `#t=` Timestamps & Transcripts (`brulion-media`), SSRF-safe Web Picture Downloads
//! (`brulion-webpicture`), Document Scan to PDF (`brulion-docscan`), and Local Hybrid Semantic
//! Search (`brulion-semantic`).
//!
//! Every vault-relative path is validated lexically and canonicalized inside the active vault root
//! so `..` traversal and symlink escapes are rejected before any read or write. Blocking disk and
//! indexing operations execute on [`tauri::async_runtime::spawn_blocking`] so the webview stays
//! responsive on desktop and Android.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::net::ToSocketAddrs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::local_ai::{
    LocalLlamaRuntime, LocalModelProgressDto, ModelKind, app_bin_dir, delete_curated_model_files,
    find_llama_binary, is_model_installed, model_received_bytes, models_dir_for,
};
use brulion_app_shell::{ShellEvent, VaultChangeReason};
use brulion_docscan::{jpeg_info, scan_pdf};
use brulion_extensions::events::Origin;
use brulion_index::search::SearchIndex;
use brulion_media::transcript::{MomentLinks, moment_link, place_transcript, transcript_text};
use brulion_media::{
    Kind as MediaKind, TimeRange, format_time, kind_of, parse_time_fragment, time_fragment,
};
use brulion_notebook::{append_block, encrypted_day_at};
use brulion_pdfoutline::{
    Limits as PdfLimits, NewAnnotation, NewAnnotationKind, add_annotations, read_annotations,
    read_outline,
};
use brulion_publish::selection::{is_encrypted_file, is_hidden_path, strip_encrypted};
use brulion_qt::geom::Rect as PdfRect;
use brulion_semantic::calibration::Calibration;
use brulion_semantic::fusion::{ScoredId, hybrid_search};
use brulion_semantic::models::{query_mean_of, semantic_model, semantic_models};
use brulion_semantic::{
    DEFAULT_CHUNK_WORDS, MAX_CHUNKS_PER_NOTE, VectorIndex, chunk_note, normalize, note_key,
    passage_excerpt,
};
use brulion_text::{fnv1a64, fold_key};
use brulion_util::paths as vault_paths;
use brulion_vault::{ChangeSource, StdFs, SystemClock, Vault, VaultClock, VaultFs, WriteOutcome};
use brulion_webpicture::{
    MAX_BYTES as WEBPICTURE_MAX_BYTES, MAX_REDIRECTS as WEBPICTURE_MAX_REDIRECTS,
    TIMEOUT_MS as WEBPICTURE_TIMEOUT_MS, Url as WebPictureUrl, attachment_name, is_private_host,
    redirect_allowed, sniff_format, web_url,
};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_http::reqwest;
use walkdir::WalkDir;

use crate::backend::AppBackend;
use crate::paths::{
    AiProviderKind, PersistedAiConfig, Resolved, SKIPPED_DIRS, TEMP_PREFIX, io_err,
    normalize_root_str, rel_from_abs, resolve_entry, validate_root,
};
use crate::rpc::SHELL_EVENT;

/// Maximum PDF file size read or annotated in memory (64 MiB).
const MAX_PDF_BYTES: u64 = 64 * 1024 * 1024;

/// Maximum single JPEG page size accepted by `docscan_to_pdf` (25 MiB).
const MAX_SCAN_PAGE_BYTES: u64 = 25 * 1024 * 1024;

/// Maximum combined size of all source JPEG pages in one `docscan_to_pdf` run (100 MiB).
const MAX_SCAN_TOTAL_BYTES: u64 = 100 * 1024 * 1024;

/// Maximum number of JPEG pages combined into a single scanned PDF.
const MAX_SCAN_PAGES: usize = 100;

/// Maximum markdown note size indexed by the local semantic indexer (4 MiB).
const MAX_NOTE_INDEX_BYTES: u64 = 4 * 1024 * 1024;

/// Maximum number of vault markdown notes scanned when looking for paired transcripts or indexing.
const MAX_VAULT_NOTES_SCANNED: usize = 10_000;

/// Dimensionality of the deterministic local bag-of-n-grams + TF-IDF embedding vectors.
pub const LOCAL_EMBEDDING_DIM: usize = 256;

/// Model identifier stamped into `VectorIndex::save` for local deterministic embeddings.
const LOCAL_EMBEDDING_MODEL_ID: &str = "local-ngram-tfidf-v1";

/// Vault-relative path to the persisted `brulion-semantic` binary vector index.
const SEMANTIC_INDEX_REL_PATH: &str = ".brulion/state/semantic-index.bin";

/// Vault-relative path to companion semantic index metadata (IDF weights, timestamps, model id).
const SEMANTIC_META_REL_PATH: &str = ".brulion/state/semantic-meta.json";

/// Maximum response body size accepted from an optional OpenAI-compatible embeddings endpoint (16 MiB).
const MAX_EMBEDDING_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

/// Timeout for optional live OpenAI-compatible embedding requests.
const EMBEDDING_HTTP_TIMEOUT_MS: u64 = 15_000;

/// Default number of hits returned by `semantic_search`.
const DEFAULT_SEMANTIC_LIMIT: usize = 20;

/// Maximum number of hits returned by `semantic_search`.
const MAX_SEMANTIC_LIMIT: usize = 100;

/// Monotonic sequence counter for atomic temporary file names in this module.
static ATOMIC_MEDIA_SEQ: AtomicU64 = AtomicU64::new(0);

// ---------------------------------------------------------------------------
// Public IPC DTOs
// ---------------------------------------------------------------------------

/// One entry in a PDF's Table of Contents / outline tree (`brulion-pdfoutline`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfOutlineEntryDto {
    pub title: String,
    pub level: usize,
    pub page: usize,
    pub top: f64,
}

/// One annotation read from a PDF page (`brulion-pdfoutline`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfAnnotationDto {
    pub page: usize,
    pub index: usize,
    pub kind: String,
    pub text: String,
    pub author: String,
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

/// Result of `pdf_inspect`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfInspectResultDto {
    pub path: String,
    pub size_bytes: u64,
    pub outline: Vec<PdfOutlineEntryDto>,
    pub annotations: Vec<PdfAnnotationDto>,
}

/// Result of `pdf_add_annotation`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfAddAnnotationResultDto {
    pub ok: bool,
    pub annotations_count: usize,
}

/// Result of `media_inspect`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaInspectResultDto {
    pub path: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_seconds: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_seconds: Option<f64>,
    pub formatted_time: String,
    pub markdown_snippet: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub existing_transcript: Option<String>,
}

/// Result of `media_save_transcript`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaSaveTranscriptResultDto {
    pub ok: bool,
    pub page_id: String,
}

/// Result of `webpicture_download`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebPictureDownloadResultDto {
    pub ok: bool,
    pub saved_path: String,
    pub size_bytes: u64,
    pub mime_type: String,
    pub markdown_embed: String,
}

/// Result of `docscan_to_pdf`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocScanToPdfResultDto {
    pub ok: bool,
    pub saved_path: String,
    pub page_count: usize,
    pub size_bytes: u64,
    pub markdown_embed: String,
}

/// Status of the active vault's local semantic index (`semantic_status`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SemanticStatusDto {
    pub indexed_notes: usize,
    pub indexed_chunks: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_indexed_at: Option<String>,
    pub vector_dim: usize,
    pub available: bool,
    /// `"llama-gguf-e5" | "openai-embeddings" | "local-fallback"`
    #[serde(default)]
    pub engine: String,
    #[serde(default)]
    pub model_id: String,
    #[serde(default)]
    pub calibrated: bool,
    #[serde(default)]
    pub model_downloaded: bool,
    #[serde(default)]
    pub runtime_available: bool,
    #[serde(default)]
    pub download_status: String,
    #[serde(default)]
    pub download_percent: u8,
    #[serde(default)]
    pub model_bytes: u64,
    #[serde(default)]
    pub received_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SemanticModelInfoDto {
    pub id: String,
    pub name: String,
    pub label: String,
    pub file_name: String,
    pub bytes: u64,
    pub received_bytes: u64,
    pub installed: bool,
    pub status: String,
    pub percent: u8,
    pub license: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SemanticModelsStatusDto {
    pub runtime_available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_path: Option<String>,
    pub models_dir: String,
    pub models: Vec<SemanticModelInfoDto>,
}

/// Result of `semantic_reindex`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SemanticReindexResultDto {
    pub ok: bool,
    pub indexed_notes: usize,
    pub indexed_chunks: usize,
    pub elapsed_ms: u64,
}

/// One fused result row from `semantic_search`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SemanticHitDto {
    pub page_id: String,
    pub path: String,
    pub title: String,
    pub snippet: String,
    pub score: f64,
    pub semantic_score: f64,
    pub lexical_score: f64,
}

/// Result of `semantic_search`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SemanticSearchResultDto {
    pub query: String,
    pub hits: Vec<SemanticHitDto>,
    pub indexed_chunks: usize,
}

// ---------------------------------------------------------------------------
// Internal companion metadata & helper structs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SemanticIndexMeta {
    model_id: String,
    last_indexed_at: String,
    #[serde(default)]
    idf: Vec<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    calibration_json: Option<String>,
}

/// Precomputed embedding vectors paired with their model identifier (`(model_id, vectors)`).
pub type PrecomputedEmbeddings = (String, Vec<Vec<f32>>);

type NoteChunksEntry = (VaultNoteSnapshot, Vec<brulion_semantic::Chunk>);

#[derive(Debug, Clone)]
struct VaultNoteSnapshot {
    path: String,
    title: String,
    clean_content: String,
}

// ---------------------------------------------------------------------------
// Path safety, atomic IO & Vault helpers
// ---------------------------------------------------------------------------

fn canonical_vault_root(vault_root: &str) -> Result<(PathBuf, String), String> {
    let root_path = validate_root(vault_root)?;
    let canonical_root =
        fs::canonicalize(&root_path).map_err(|e| io_err(&e, &root_path.to_string_lossy()))?;
    let root_norm = normalize_root_str(&root_path.to_string_lossy());
    Ok((canonical_root, root_norm))
}

fn resolve_existing_vault_file(
    vault_root: &str,
    rel_path: &str,
) -> Result<(PathBuf, String), String> {
    let (canonical_root, root_norm) = canonical_vault_root(vault_root)?;
    let resolved = resolve_entry(&root_norm, rel_path)?;
    let canonical_file = fs::canonicalize(&resolved.abs).map_err(|e| io_err(&e, &resolved.rel))?;
    if !canonical_file.starts_with(&canonical_root) {
        return Err(format!(
            "EINVAL: path escapes active vault root: {}",
            resolved.rel
        ));
    }
    let meta = fs::metadata(&canonical_file).map_err(|e| io_err(&e, &resolved.rel))?;
    if !meta.is_file() {
        return Err(format!(
            "EINVAL: expected a regular file inside vault: {}",
            resolved.rel
        ));
    }
    Ok((canonical_file, resolved.rel))
}

fn ensure_parent_within_canonical(dest_file: &Path, canonical_root: &Path) -> Result<(), String> {
    let parent = dest_file
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| format!("EINVAL: invalid destination path: {}", dest_file.display()))?;
    fs::create_dir_all(parent).map_err(|e| io_err(&e, &parent.to_string_lossy()))?;
    let canonical_parent =
        fs::canonicalize(parent).map_err(|e| io_err(&e, &parent.to_string_lossy()))?;
    if !canonical_parent.starts_with(canonical_root) {
        return Err(format!(
            "EINVAL: destination escapes active vault root: {}",
            dest_file.display()
        ));
    }
    Ok(())
}

fn allocate_temp_file(parent: &Path, tag: &str) -> Result<(PathBuf, File), String> {
    let pid = std::process::id();
    for _ in 0..64 {
        let seq = ATOMIC_MEDIA_SEQ.fetch_add(1, Ordering::Relaxed);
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
        .ok_or_else(|| format!("EINVAL: invalid file path: {}", dest.display()))?;
    fs::create_dir_all(parent).map_err(|e| io_err(&e, &parent.to_string_lossy()))?;

    let (tmp_path, mut file) = allocate_temp_file(parent, "media")?;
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

fn next_non_colliding_asset_path(
    vault_root_norm: &str,
    file_name: &str,
) -> Result<(PathBuf, String), String> {
    let clean_name = vault_paths::sanitize_file_name(file_name);
    let safe_name = if clean_name.is_empty() {
        "asset.bin".to_owned()
    } else {
        clean_name
    };
    let initial_rel = format!("assets/{safe_name}");
    let resolved = resolve_entry(vault_root_norm, &initial_rel)?;
    if !resolved.abs.exists() {
        return Ok((resolved.abs, resolved.rel));
    }

    let (stem, ext) = match safe_name.rfind('.') {
        Some(dot) if dot > 0 => (&safe_name[..dot], &safe_name[dot..]),
        _ => (safe_name.as_str(), ""),
    };
    for suffix in 2..10_000 {
        let candidate_rel = format!("assets/{stem} {suffix}{ext}");
        let candidate = resolve_entry(vault_root_norm, &candidate_rel)?;
        if !candidate.abs.exists() {
            return Ok((candidate.abs, candidate.rel));
        }
    }
    Err(format!(
        "EEXIST: could not allocate unique asset path for {initial_rel}"
    ))
}

fn open_native_vault(vault_root: &str) -> Result<Vault, String> {
    let root_path = validate_root(vault_root)?;
    let root_norm = normalize_root_str(&root_path.to_string_lossy());
    let fs_impl: Arc<dyn VaultFs> = Arc::new(StdFs::new());
    let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
    let mut vault = Vault::new(&root_norm, "", fs_impl, clock);
    vault
        .open()
        .map_err(|e| format!("Cannot open active vault: {e}"))?;
    Ok(vault)
}

/// Test seam: runs between reading a note and writing it back, so tests can play "another
/// program edits the note right now".
#[cfg(test)]
fn before_note_write(abs: &Path) {
    tests::BEFORE_NOTE_WRITE.with(|hook| {
        if let Some(hook) = hook.borrow_mut().as_mut() {
            hook(abs);
        }
    });
}

#[cfg(not(test))]
fn before_note_write(_abs: &Path) {}

/// The Markdown page `page_id` for a link that will go into it, which may still be to be made: never
/// an encrypted one, whose file is no text, nor a plain one beside a day's encrypted page.
fn page_for_embed(vault_root: &str, page_id: &str) -> Result<(Vault, Resolved), String> {
    let (canonical_root, root_norm) = canonical_vault_root(vault_root)?;
    let resolved = resolve_entry(&root_norm, page_id.trim())?;
    if !vault_paths::is_markdown(&resolved.rel) {
        return Err(format!(
            "EINVAL: target page must be a Markdown note: {}",
            resolved.rel
        ));
    }
    let is_there = resolved.abs.exists();
    if is_there {
        let canonical_page =
            fs::canonicalize(&resolved.abs).map_err(|e| io_err(&e, &resolved.rel))?;
        if !canonical_page.starts_with(&canonical_root) {
            return Err(format!(
                "EINVAL: target page escapes active vault root: {}",
                resolved.rel
            ));
        }
    }
    let mut vault = open_native_vault(vault_root)?;
    refuse_encrypted_day(&mut vault, &resolved.rel)?;
    match vault.read_binary(&resolved.rel) {
        Some(bytes) => {
            utf8_text(&resolved.rel, &bytes)?;
        }
        None if is_there => {
            return Err(format!("EIO: cannot read target page: {}", resolved.rel));
        }
        None => {}
    }
    if !is_there {
        ensure_parent_within_canonical(&resolved.abs, &canonical_root)?;
    }
    Ok((vault, resolved))
}

/// Whether a link can go into the page `page_id`: asked before the scan is saved.
fn check_page_for_embed(vault_root: &str, page_id: &str) -> Result<(), String> {
    page_for_embed(vault_root, page_id).map(|_| ())
}

/// [`check_page_for_embed`] of a page that is not made for the link.
pub(crate) fn check_page_is_there(vault_root: &str, page_id: &str) -> Result<(), String> {
    let (mut vault, page) = page_for_embed(vault_root, page_id)?;
    match vault.read_binary(&page.rel) {
        Some(_) => Ok(()),
        None => Err(format!(
            "ENOENT: the page is not there any more: {}",
            page.rel
        )),
    }
}

/// Adds the link of a scan as the last item of the page `page_id`.
pub(crate) fn append_scan_to_page(
    vault_root: &str,
    page_id: &str,
    markdown_embed: &str,
) -> Result<(), String> {
    let (mut vault, page) = page_for_embed(vault_root, page_id)?;
    update_note_text(&mut vault, &page.rel, &page.abs, false, |existing| {
        append_block(existing, &format!("- {markdown_embed}"))
    })
}

fn append_markdown_embed_to_page(
    vault_root: &str,
    page_id: &str,
    markdown_embed: &str,
) -> Result<String, String> {
    let (mut vault, page) = page_for_embed(vault_root, page_id)?;
    update_note_text(&mut vault, &page.rel, &page.abs, true, |existing| {
        append_block(existing, &separated_block(existing, markdown_embed))
    })?;
    Ok(page.rel)
}

/// How often a note update is tried when another program keeps changing the note between our
/// read and our compare-and-swap write.
const NOTE_UPDATE_ATTEMPTS: usize = 3;

/// `block` to append to `existing` with a blank line above it (none in an empty note).
fn separated_block(existing: &str, block: &str) -> String {
    if existing.trim().is_empty() {
        block.to_owned()
    } else {
        format!("\n{block}")
    }
}

/// The text of a note that is written back: decoded lossily, it would lose its letters.
fn utf8_text(rel: &str, bytes: &[u8]) -> Result<String, String> {
    if std::str::from_utf8(bytes).is_err() {
        return Err(format!(
            "Cannot change {rel}: the file is not valid UTF-8 text"
        ));
    }
    Ok(brulion_vault::util::decode_utf8(bytes))
}

fn refuse_encrypted_day(vault: &mut Vault, rel: &str) -> Result<(), String> {
    match encrypted_day_at(vault, rel) {
        Some(day) => Err(format!("Cannot write {rel}: {day}")),
        None => Ok(()),
    }
}

/// Rewrites the note `rel` (at `abs`) as `edit` of its current text with a compare-and-swap
/// write, so a change another program makes meanwhile is never overwritten: the edit is made
/// again on the new text, and after [`NOTE_UPDATE_ATTEMPTS`] an error is returned. A missing note
/// is edited from "" (and so created) when `create` is set; an existing note that cannot be read
/// is an error and stays as it is.
fn update_note_text(
    vault: &mut Vault,
    rel: &str,
    abs: &Path,
    create: bool,
    mut edit: impl FnMut(&str) -> String,
) -> Result<(), String> {
    for _ in 0..NOTE_UPDATE_ATTEMPTS {
        let bytes = vault.read_binary(rel);
        if bytes.is_none() {
            match fs::metadata(abs) {
                Err(e) if e.kind() == io::ErrorKind::NotFound && create => {
                    // (A sync may have brought the day's encrypted page in its place.)
                    refuse_encrypted_day(vault, rel)?;
                }
                Err(e) => return Err(io_err(&e, rel)),
                Ok(_) => {
                    return Err(match File::open(abs) {
                        Err(e) => io_err(&e, rel),
                        Ok(_) => format!("EIO: cannot read target page: {rel}"),
                    });
                }
            }
        }
        let existing = match &bytes {
            Some(bytes) => utf8_text(rel, bytes)?,
            None => String::new(),
        };
        let updated = edit(&existing);
        before_note_write(abs);
        let written = match &bytes {
            Some(bytes) => vault.write_text_over(rel, &updated, bytes, ChangeSource::System),
            None => vault.write_text_if_unchanged(rel, &updated, "", ChangeSource::System),
        };
        match written {
            WriteOutcome::Written => return Ok(()),
            WriteOutcome::Changed => continue,
            WriteOutcome::Failed => {
                return Err(format!(
                    "Cannot write target page {rel}: {}",
                    vault.error_string()
                ));
            }
        }
    }
    Err(format!(
        "EAGAIN: target page {rel} kept being changed by another program; nothing was \
         inserted, try again"
    ))
}

fn current_local_timestamp_string() -> String {
    let local = TimeZone::system().to_datetime(Timestamp::now());
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        local.year(),
        local.month(),
        local.day(),
        local.hour(),
        local.minute(),
        local.second()
    )
}

fn active_vault_root<R: Runtime>(app: &AppHandle<R>) -> Result<String, String> {
    let state = app.state::<Mutex<AppBackend>>();
    let backend = state.lock().unwrap_or_else(|e| e.into_inner());
    backend
        .active_vault_path()
        .map(str::to_owned)
        .ok_or_else(|| "No vault is currently open".to_owned())
}

fn active_vault_and_ai_config<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<(String, PersistedAiConfig), String> {
    let state = app.state::<Mutex<AppBackend>>();
    let backend = state.lock().unwrap_or_else(|e| e.into_inner());
    let root = backend
        .active_vault_path()
        .map(str::to_owned)
        .ok_or_else(|| "No vault is currently open".to_owned())?;
    let ai_cfg = backend.ai_config();
    Ok((root, ai_cfg))
}

async fn refresh_backend_and_emit<R: Runtime>(
    app: &AppHandle<R>,
    vault_root: String,
) -> Result<(), String> {
    let app_for_refresh = app.clone();
    let events = tauri::async_runtime::spawn_blocking(move || {
        let state = app_for_refresh.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend.on_external_change(&vault_root, Origin::App);
        let mut drained = backend.drain_events();
        if !drained
            .iter()
            .any(|ev| matches!(ev, ShellEvent::VaultChanged { .. }))
        {
            drained.push(ShellEvent::VaultChanged {
                vault_path: vault_root,
                reason: VaultChangeReason::Pages,
            });
        }
        drained
    })
    .await
    .map_err(|e| format!("Vault refresh task failed: {e}"))?;

    for ev in events {
        if let Err(e) = app.emit(SHELL_EVENT, ev) {
            log::warn!("cannot emit {SHELL_EVENT}: {e}");
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 1 & 2. PDF Outline & Annotations (`brulion-pdfoutline`)
// ---------------------------------------------------------------------------

/// Inspects a vault PDF's outline tree and existing annotations using `brulion-pdfoutline`.
pub fn pdf_inspect_blocking(
    vault_root: &str,
    relative_path: &str,
) -> Result<PdfInspectResultDto, String> {
    let (canonical_file, rel) = resolve_existing_vault_file(vault_root, relative_path)?;
    let meta = fs::metadata(&canonical_file).map_err(|e| io_err(&e, &rel))?;
    let size_bytes = meta.len();
    if size_bytes > MAX_PDF_BYTES {
        return Err(format!(
            "PDF exceeds maximum size limit ({} MB): {rel}",
            MAX_PDF_BYTES / (1024 * 1024)
        ));
    }

    let bytes = fs::read(&canonical_file).map_err(|e| io_err(&e, &rel))?;
    let header_window = &bytes[..bytes.len().min(1024)];
    if !header_window.windows(4).any(|w| w == b"%PDF") {
        return Err(format!("EINVAL: file is not a valid PDF document: {rel}"));
    }

    let limits = PdfLimits::default();
    let outline = read_outline(&bytes, &limits)
        .into_iter()
        .map(|entry| PdfOutlineEntryDto {
            title: entry.title,
            level: entry.level,
            page: entry.page,
            top: entry.top,
        })
        .collect();

    let annotations = read_annotations(&bytes, &limits)
        .into_iter()
        .map(|ann| PdfAnnotationDto {
            page: ann.page,
            index: ann.index,
            kind: ann.kind,
            text: ann.text,
            author: ann.author,
            left: ann.area.x,
            top: ann.area.y,
            width: ann.area.w,
            height: ann.area.h,
        })
        .collect();

    Ok(PdfInspectResultDto {
        path: rel,
        size_bytes,
        outline,
        annotations,
    })
}

/// Appends an incremental note annotation to a vault PDF via `brulion-pdfoutline`.
pub fn pdf_add_annotation_blocking(
    vault_root: &str,
    relative_path: &str,
    page: u32,
    text: &str,
    author: Option<&str>,
) -> Result<PdfAddAnnotationResultDto, String> {
    let trimmed_text = text.trim();
    if trimmed_text.is_empty() {
        return Err("Annotation text must not be empty".to_owned());
    }
    if page == 0 {
        return Err("PDF page number must be 1 or greater".to_owned());
    }
    let page_i32 =
        i32::try_from(page).map_err(|_| "PDF page number exceeds supported range".to_owned())?;

    let (canonical_file, rel) = resolve_existing_vault_file(vault_root, relative_path)?;
    let meta = fs::metadata(&canonical_file).map_err(|e| io_err(&e, &rel))?;
    if meta.len() > MAX_PDF_BYTES {
        return Err(format!(
            "PDF exceeds maximum size limit ({} MB): {rel}",
            MAX_PDF_BYTES / (1024 * 1024)
        ));
    }

    let bytes = fs::read(&canonical_file).map_err(|e| io_err(&e, &rel))?;
    let limits = PdfLimits::default();
    let now = TimeZone::system().to_datetime(Timestamp::now());
    let new_annotation = NewAnnotation {
        kind: NewAnnotationKind::Note,
        page: page_i32,
        areas: vec![PdfRect::new(0.08, 0.08, 0.04, 0.04)],
        text: trimmed_text.to_owned(),
        author: author.unwrap_or_default().trim().to_owned(),
        when: Some(now),
        red: 1.0,
        green: 0.85,
        blue: 0.2,
    };

    let updated = add_annotations(&bytes, std::slice::from_ref(&new_annotation), &limits)
        .map_err(|e| format!("Cannot annotate PDF ({}): {rel}", e.code()))?;
    write_bytes_atomic(&canonical_file, &updated)?;
    let annotations_count = read_annotations(&updated, &limits).len();

    Ok(PdfAddAnnotationResultDto {
        ok: true,
        annotations_count,
    })
}

// ---------------------------------------------------------------------------
// 3 & 4. Audio / Video `#t=` Timestamps & Transcripts (`brulion-media`)
// ---------------------------------------------------------------------------

fn parse_media_fragment_relaxed(raw: &str) -> TimeRange {
    let trimmed = raw.trim();
    let stripped = trimmed.strip_prefix('#').unwrap_or(trimmed).trim();
    if stripped.is_empty() {
        return TimeRange::default();
    }
    let direct = parse_time_fragment(stripped);
    if direct.is_valid() {
        return direct;
    }
    if !stripped.contains('=') {
        return parse_time_fragment(&format!("t={stripped}"));
    }
    TimeRange::default()
}

fn find_paired_transcript_in_vault(vault_root: &str, media_rel: &str) -> Option<String> {
    let (canonical_root, root_norm) = canonical_vault_root(vault_root).ok()?;
    let basename = vault_paths::basename(media_rel);

    // 1. Check dedicated sibling `<stem>.transcript.md` if present.
    let stem_rel = match media_rel.rfind('.') {
        Some(dot) if dot > 0 => format!("{}.transcript.md", &media_rel[..dot]),
        _ => format!("{media_rel}.transcript.md"),
    };
    if let Ok(resolved) = resolve_entry(&root_norm, &stem_rel)
        && resolved.abs.is_file()
        && let Ok(canonical) = fs::canonicalize(&resolved.abs)
        && canonical.starts_with(&canonical_root)
        && let Ok(text) = fs::read_to_string(&canonical)
    {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.chars().take(2000).collect());
        }
    }

    // 2. Scan vault Markdown notes for an embed of `media_rel` or its basename and extract the
    //    paragraph immediately underneath it.
    let mut scanned = 0usize;
    let walker = WalkDir::new(&canonical_root).into_iter().filter_entry(|e| {
        if e.depth() == 0 {
            return true;
        }
        let name = e.file_name().to_string_lossy();
        !SKIPPED_DIRS.contains(&name.as_ref()) && !name.starts_with('.')
    });

    for entry in walker.flatten() {
        if scanned >= MAX_VAULT_NOTES_SCANNED {
            break;
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let Some(rel) = rel_from_abs(&canonical_root, entry.path()) else {
            continue;
        };
        if !vault_paths::is_markdown(&rel) || is_encrypted_file(&rel) || is_hidden_path(&rel) {
            continue;
        }
        scanned += 1;
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.len() > MAX_NOTE_INDEX_BYTES {
            continue;
        }
        let Ok(content) = fs::read_to_string(entry.path()) else {
            continue;
        };
        if !content.contains(media_rel) && (basename.is_empty() || !content.contains(basename)) {
            continue;
        }
        let lines: Vec<&str> = content.lines().collect();
        for (idx, line) in lines.iter().enumerate() {
            let is_embed = (line.contains("![[") || line.contains("!["))
                && (line.contains(media_rel) || (!basename.is_empty() && line.contains(basename)));
            if !is_embed {
                continue;
            }
            for candidate in lines.iter().skip(idx + 1) {
                let trimmed = candidate.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if trimmed.starts_with("![[")
                    || trimmed.starts_with("![")
                    || trimmed.starts_with('#')
                {
                    break;
                }
                return Some(trimmed.chars().take(2000).collect());
            }
        }
    }
    None
}

/// Inspects a vault audio/video attachment, parsing optional `#t=` time fragments and generating a
/// canonical timestamped Markdown embed snippet via `brulion-media`.
pub fn media_inspect_blocking(
    vault_root: &str,
    relative_path: &str,
    fragment: Option<&str>,
) -> Result<MediaInspectResultDto, String> {
    let (raw_path, embedded_frag) = match relative_path.split_once('#') {
        Some((p, f)) => (p, Some(f)),
        None => (relative_path, None),
    };
    let (_, rel) = resolve_existing_vault_file(vault_root, raw_path)?;
    let effective_frag = fragment
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| embedded_frag.map(str::trim).filter(|s| !s.is_empty()))
        .unwrap_or("");

    let range = parse_media_fragment_relaxed(effective_frag);
    let kind = match kind_of(&rel) {
        MediaKind::Audio => "audio",
        MediaKind::Video => "video",
        MediaKind::None => "other",
    }
    .to_owned();

    let start_seconds = range.start_ms.map(|ms| ms as f64 / 1000.0);
    let end_seconds = range.end_ms.map(|ms| ms as f64 / 1000.0);
    let formatted_time = match (range.start_ms, range.end_ms) {
        (Some(start), Some(end)) => {
            format!("{} – {}", format_time(start, end), format_time(end, end))
        }
        (Some(start), None) => format_time(start, -1),
        (None, Some(end)) => format!("0:00 – {}", format_time(end, end)),
        (None, None) => "0:00".to_owned(),
    };
    let canonical_frag = time_fragment(&range);
    let markdown_snippet = if canonical_frag.is_empty() {
        format!("![[{rel}]]")
    } else {
        format!("![[{rel}#{canonical_frag}]]")
    };
    let existing_transcript = find_paired_transcript_in_vault(vault_root, &rel);

    Ok(MediaInspectResultDto {
        path: rel,
        kind,
        start_seconds,
        end_seconds,
        formatted_time,
        markdown_snippet,
        existing_transcript,
    })
}

/// Formats and inserts a transcript block beneath the recording embed in `page_id` using
/// `brulion-media::transcript`.
pub fn media_save_transcript_blocking(
    vault_root: &str,
    relative_path: &str,
    page_id: &str,
    transcript_text_raw: &str,
    timestamp_seconds: Option<f64>,
) -> Result<MediaSaveTranscriptResultDto, String> {
    let (_, media_rel) = resolve_existing_vault_file(vault_root, relative_path)?;
    let (canonical_root, root_norm) = canonical_vault_root(vault_root)?;
    let page_resolved = resolve_entry(&root_norm, page_id.trim())?;
    if !vault_paths::is_markdown(&page_resolved.rel) {
        return Err(format!(
            "EINVAL: target page must be a Markdown note: {}",
            page_resolved.rel
        ));
    }
    if page_resolved.abs.exists() {
        let canonical_page =
            fs::canonicalize(&page_resolved.abs).map_err(|e| io_err(&e, &page_resolved.rel))?;
        if !canonical_page.starts_with(&canonical_root) {
            return Err(format!(
                "EINVAL: target page escapes active vault root: {}",
                page_resolved.rel
            ));
        }
    } else {
        return Err(format!(
            "ENOENT: target page does not exist: {}",
            page_resolved.rel
        ));
    }

    let trimmed_transcript = transcript_text_raw.trim();
    let cleaned = transcript_text(std::slice::from_ref(&trimmed_transcript));
    if cleaned.is_empty() {
        return Err("Transcript text must not be empty".to_owned());
    }

    let block_text = match timestamp_seconds {
        Some(secs) if secs.is_finite() && secs >= 0.0 => {
            let ms = (secs * 1000.0).round() as i64;
            let links = MomentLinks {
                wiki: true,
                target: media_rel.clone(),
                duration_ms: -1,
            };
            let link = moment_link(&links, ms);
            if link.is_empty() {
                cleaned
            } else {
                format!("{link} {cleaned}")
            }
        }
        _ => cleaned,
    };

    let mut vault = open_native_vault(vault_root)?;
    let embed = format!("![[{media_rel}]]");
    update_note_text(
        &mut vault,
        &page_resolved.rel,
        &page_resolved.abs,
        false,
        |existing| {
            if let Some(placed) = place_transcript(existing, &media_rel, None, &block_text) {
                return placed.content;
            }
            let with_embed = append_block(existing, &separated_block(existing, &embed));
            place_transcript(&with_embed, &media_rel, None, &block_text).map_or_else(
                || append_block(&with_embed, &format!("\n{block_text}")),
                |p| p.content,
            )
        },
    )?;

    Ok(MediaSaveTranscriptResultDto {
        ok: true,
        page_id: page_resolved.rel,
    })
}

// ---------------------------------------------------------------------------
// 5. Web Picture Download to `assets/` (`brulion-webpicture`)
// ---------------------------------------------------------------------------

/// Validates that `raw` is a public `http://` or `https://` URL (never loopback, link-local,
/// private LAN, or non-HTTP schemes such as `file://`) via `brulion-webpicture`.
pub fn validate_public_webpicture_url(raw: &str) -> Result<WebPictureUrl, String> {
    let trimmed = raw.trim();
    let parsed = web_url(trimmed)
        .ok_or_else(|| "URL must be a valid http:// or https:// image address".to_owned())?;
    let host = parsed.host();
    if host.is_empty() || is_private_host(&host) {
        return Err(format!(
            "Refused private, loopback, or link-local host: {host}"
        ));
    }
    Ok(parsed)
}

fn mime_type_for_format(format: &str) -> &'static str {
    match format {
        "png" => "image/png",
        "jpg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "avif" => "image/avif",
        "svg" => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

fn build_webpicture_filename(
    final_url: &WebPictureUrl,
    format: &str,
    target_name: Option<&str>,
) -> String {
    if let Some(custom) = target_name.map(str::trim).filter(|s| !s.is_empty()) {
        let mut clean = vault_paths::sanitize_file_name(custom);
        if !clean.is_empty() && clean != "Untitled" {
            let lower = clean.to_ascii_lowercase();
            let has_ext = if format == "jpg" {
                lower.ends_with(".jpg") || lower.ends_with(".jpeg") || lower.ends_with(".jpe")
            } else {
                lower.ends_with(&format!(".{format}"))
            };
            if !has_ext {
                clean.push('.');
                clean.push_str(format);
            }
            return clean;
        }
    }
    attachment_name(final_url, format)
}

pub(crate) fn verify_resolved_host_is_public(url: &reqwest::Url) -> Result<(), String> {
    let host = url
        .host_str()
        .filter(|h| !h.is_empty())
        .ok_or_else(|| "URL has no host".to_owned())?;
    if is_private_host(host) {
        return Err(format!(
            "Refused private, loopback, or link-local host: {host}"
        ));
    }
    let port = url.port_or_known_default().unwrap_or(443);
    if let Ok(addrs) = (host, port).to_socket_addrs() {
        for addr in addrs {
            let ip_text = addr.ip().to_string();
            if is_private_host(&ip_text) {
                return Err(format!(
                    "Refused host resolving to private or loopback IP: {host}"
                ));
            }
        }
    }
    Ok(())
}

async fn download_webpicture_bytes(raw_url: &str) -> Result<(WebPictureUrl, Vec<u8>), String> {
    let initial = validate_public_webpicture_url(raw_url)?;
    let timeout_ms = u64::try_from(WEBPICTURE_TIMEOUT_MS).unwrap_or(30_000);
    let max_bytes = usize::try_from(WEBPICTURE_MAX_BYTES).unwrap_or(20 * 1024 * 1024);
    let max_bytes_u64 = u64::try_from(max_bytes).unwrap_or(u64::MAX);

    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_millis(timeout_ms))
        .build()
        .map_err(|e| format!("Cannot initialize HTTP client: {e}"))?;

    let mut current_qurl = initial;
    let mut current_str = current_qurl.to_encoded();

    for hop in 0..=WEBPICTURE_MAX_REDIRECTS {
        let req_url =
            reqwest::Url::parse(&current_str).map_err(|e| format!("Invalid image URL ({e})"))?;
        let url_for_dns = req_url.clone();
        tauri::async_runtime::spawn_blocking(move || verify_resolved_host_is_public(&url_for_dns))
            .await
            .map_err(|e| format!("DNS validation task failed: {e}"))??;

        let mut resp = client
            .get(req_url.clone())
            .header(
                "Accept",
                "image/avif,image/webp,image/png,image/jpeg,image/gif,image/svg+xml,image/*;q=0.8",
            )
            .header("User-Agent", "Mozilla/5.0")
            .header("Accept-Language", "*")
            .send()
            .await
            .map_err(|e| format!("Image download failed: {}", e.without_url()))?;

        let status = resp.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if hop >= WEBPICTURE_MAX_REDIRECTS {
                return Err("Too many redirects while downloading image".to_owned());
            }
            let location = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| "Redirect response missing Location header".to_owned())?;
            let joined = req_url
                .join(location)
                .map_err(|e| format!("Invalid redirect target URL ({e})"))?;
            let next_qurl = web_url(joined.as_str())
                .ok_or_else(|| "Redirect target is not a valid http(s) URL".to_owned())?;
            if is_private_host(&next_qurl.host())
                || !redirect_allowed(&current_qurl, &next_qurl, &is_private_host)
            {
                return Err("Refused redirect to private or insecure host".to_owned());
            }
            current_str = joined.to_string();
            current_qurl = next_qurl;
            continue;
        }

        if !(200..300).contains(&status) {
            return Err(format!("Image server returned HTTP {status}"));
        }
        if let Some(len) = resp.content_length()
            && len > max_bytes_u64
        {
            return Err(format!(
                "Image exceeds maximum allowed size ({} MB)",
                max_bytes / (1024 * 1024)
            ));
        }

        let mut data = Vec::new();
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| format!("Failed reading image bytes: {}", e.without_url()))?
        {
            if data.len().saturating_add(chunk.len()) > max_bytes {
                return Err(format!(
                    "Image exceeds maximum allowed size ({} MB)",
                    max_bytes / (1024 * 1024)
                ));
            }
            data.extend_from_slice(&chunk);
        }

        let format = sniff_format(&data);
        if format.is_empty() {
            return Err("Downloaded content is not a recognized image format".to_owned());
        }
        return Ok((current_qurl, data));
    }

    Err("Too many redirects while downloading image".to_owned())
}

/// Persists verified downloaded image bytes into `assets/` and optionally embeds them in a note.
pub fn save_webpicture_to_vault_blocking(
    vault_root: &str,
    final_url: &WebPictureUrl,
    data: &[u8],
    target_name: Option<&str>,
    insert_into_page_id: Option<&str>,
) -> Result<WebPictureDownloadResultDto, String> {
    let format = sniff_format(data);
    if format.is_empty() {
        return Err("Bytes are not a recognized image format".to_owned());
    }
    let page_id = insert_into_page_id.map(str::trim).filter(|s| !s.is_empty());
    if let Some(page_id) = page_id {
        check_page_for_embed(vault_root, page_id)?;
    }
    let (canonical_root, root_norm) = canonical_vault_root(vault_root)?;
    let filename = build_webpicture_filename(final_url, format, target_name);
    let (dest_abs, saved_rel) = next_non_colliding_asset_path(&root_norm, &filename)?;
    ensure_parent_within_canonical(&dest_abs, &canonical_root)?;
    write_bytes_atomic(&dest_abs, data)?;

    let markdown_embed = format!("![[{saved_rel}]]");
    if let Some(page_id) = page_id {
        append_markdown_embed_to_page(vault_root, page_id, &markdown_embed)
            .map_err(|e| format!("Saved {saved_rel}, but its link is in no note: {e}"))?;
    }

    Ok(WebPictureDownloadResultDto {
        ok: true,
        saved_path: saved_rel,
        size_bytes: data.len() as u64,
        mime_type: mime_type_for_format(format).to_owned(),
        markdown_embed,
    })
}

// ---------------------------------------------------------------------------
// 6. Document Scan to PDF (`brulion-docscan`)
// ---------------------------------------------------------------------------

fn resolve_scan_source_path(vault_root: &str, raw_path: &str) -> Result<PathBuf, String> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err("EINVAL: scan source image path must not be empty".to_owned());
    }
    if trimmed.contains('\0') {
        return Err("EINVAL: scan source image path contains a NUL byte".to_owned());
    }
    let path = Path::new(trimmed);
    if !path.is_absolute() {
        let (canonical_file, _) = resolve_existing_vault_file(vault_root, trimmed)?;
        return Ok(canonical_file);
    }
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(format!(
            "EINVAL: scan source path must not contain '..': {trimmed}"
        ));
    }
    let canonical = fs::canonicalize(path).map_err(|e| io_err(&e, trimmed))?;
    let meta = fs::metadata(&canonical).map_err(|e| io_err(&e, trimmed))?;
    if !meta.is_file() {
        return Err(format!(
            "EINVAL: scan source path is not a regular file: {trimmed}"
        ));
    }
    Ok(canonical)
}

/// Converts one or more photographed JPEG pages into a single multi-page scanned PDF inside
/// `assets/` via `brulion-docscan::jpeg_info` and `brulion-docscan::scan_pdf`.
pub fn docscan_to_pdf_blocking(
    vault_root: &str,
    source_image_paths: &[String],
    output_name: Option<&str>,
    insert_into_page_id: Option<&str>,
) -> Result<DocScanToPdfResultDto, String> {
    if source_image_paths.is_empty() {
        return Err("At least one JPEG image is required to create a scanned PDF".to_owned());
    }
    if source_image_paths.len() > MAX_SCAN_PAGES {
        return Err(format!(
            "Too many scan pages (maximum {MAX_SCAN_PAGES} pages per PDF)"
        ));
    }

    let page_id = insert_into_page_id.map(str::trim).filter(|s| !s.is_empty());
    if let Some(page_id) = page_id {
        check_page_for_embed(vault_root, page_id)?;
    }
    let (canonical_root, root_norm) = canonical_vault_root(vault_root)?;
    let mut pages: Vec<Vec<u8>> = Vec::with_capacity(source_image_paths.len());
    let mut total_input_bytes: u64 = 0;

    for raw in source_image_paths {
        let abs = resolve_scan_source_path(vault_root, raw)?;
        let meta = fs::metadata(&abs).map_err(|e| io_err(&e, raw))?;
        let file_len = meta.len();
        if file_len > MAX_SCAN_PAGE_BYTES {
            return Err(format!(
                "Scan image exceeds {} MB limit: {raw}",
                MAX_SCAN_PAGE_BYTES / (1024 * 1024)
            ));
        }
        total_input_bytes = total_input_bytes.saturating_add(file_len);
        if total_input_bytes > MAX_SCAN_TOTAL_BYTES {
            return Err(format!(
                "Combined scan images exceed {} MB limit",
                MAX_SCAN_TOTAL_BYTES / (1024 * 1024)
            ));
        }

        let bytes = fs::read(&abs).map_err(|e| io_err(&e, raw))?;
        if jpeg_info(&bytes).is_none() {
            return Err(format!(
                "Unsupported scan image format (valid JPEG required): {raw}"
            ));
        }
        pages.push(bytes);
    }

    let pdf_bytes = scan_pdf(&pages);
    if pdf_bytes.is_empty() {
        return Err("Failed to generate scanned PDF from JPEG images".to_owned());
    }

    let file_name = match output_name.map(str::trim).filter(|s| !s.is_empty()) {
        Some(custom) => {
            let mut clean = vault_paths::sanitize_file_name(custom);
            if clean.is_empty() || clean == "Untitled" {
                "Scan.pdf".to_owned()
            } else if clean.to_ascii_lowercase().ends_with(".pdf") {
                clean
            } else {
                clean.push_str(".pdf");
                clean
            }
        }
        None => {
            let local = TimeZone::system().to_datetime(Timestamp::now());
            format!(
                "Scan {:04}-{:02}-{:02} {:02}.{:02}.pdf",
                local.year(),
                local.month(),
                local.day(),
                local.hour(),
                local.minute()
            )
        }
    };

    let (dest_abs, saved_rel) = next_non_colliding_asset_path(&root_norm, &file_name)?;
    ensure_parent_within_canonical(&dest_abs, &canonical_root)?;
    write_bytes_atomic(&dest_abs, &pdf_bytes)?;

    let markdown_embed = format!("![[{saved_rel}]]");
    if let Some(page_id) = page_id {
        append_markdown_embed_to_page(vault_root, page_id, &markdown_embed)
            .map_err(|e| format!("Saved {saved_rel}, but its link is in no note: {e}"))?;
    }

    Ok(DocScanToPdfResultDto {
        ok: true,
        saved_path: saved_rel,
        page_count: pages.len(),
        size_bytes: pdf_bytes.len() as u64,
        markdown_embed,
    })
}

// ---------------------------------------------------------------------------
// 7, 8 & 9. Local Hybrid Semantic Search (`brulion-semantic`)
// ---------------------------------------------------------------------------

fn derive_note_title(rel_path: &str, content: &str) -> String {
    for line in content.lines().take(24) {
        if let Some(clean) = line
            .trim()
            .strip_prefix("# ")
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return clean.to_owned();
        }
    }
    let base = vault_paths::basename(rel_path);
    base.strip_suffix(".md")
        .or_else(|| base.strip_suffix(".MD"))
        .unwrap_or(base)
        .to_owned()
}

fn collect_indexable_notes(vault_root: &str) -> Result<Vec<VaultNoteSnapshot>, String> {
    let (canonical_root, _) = canonical_vault_root(vault_root)?;
    let mut notes = Vec::new();

    let walker = WalkDir::new(&canonical_root).into_iter().filter_entry(|e| {
        if e.depth() == 0 {
            return true;
        }
        let name = e.file_name().to_string_lossy();
        !SKIPPED_DIRS.contains(&name.as_ref()) && !name.starts_with('.')
    });

    for entry in walker.flatten() {
        if notes.len() >= MAX_VAULT_NOTES_SCANNED {
            break;
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let Some(rel) = rel_from_abs(&canonical_root, entry.path()) else {
            continue;
        };
        if !vault_paths::is_markdown(&rel)
            || is_encrypted_file(&rel)
            || is_hidden_path(&rel)
            || vault_paths::is_conflict_copy(&rel)
        {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.len() > MAX_NOTE_INDEX_BYTES {
            continue;
        }
        let Ok(raw) = fs::read_to_string(entry.path()) else {
            continue;
        };
        let stripped = strip_encrypted(&raw);
        if stripped.whole_page {
            continue;
        }
        let title = derive_note_title(&rel, &stripped.text);
        notes.push(VaultNoteSnapshot {
            path: rel,
            title,
            clean_content: stripped.text,
        });
    }

    notes.sort_by_key(|n| n.path.clone());
    Ok(notes)
}

fn extract_folded_words(text: &str) -> Vec<String> {
    let folded = fold_key(text);
    let mut words = Vec::new();
    let mut current = String::new();
    for ch in folded.chars() {
        if ch.is_alphanumeric() {
            current.push(ch);
        } else if !current.is_empty() {
            if current.chars().count() >= 2 {
                words.push(std::mem::take(&mut current));
            } else {
                current.clear();
            }
        }
    }
    if current.chars().count() >= 2 {
        words.push(current);
    }
    words
}

fn hash_feature_bucket(feature: &str, dim: usize) -> (usize, f32) {
    let dim = dim.max(1);
    let h1 = fnv1a64(feature.as_bytes());
    let mut seeded = Vec::with_capacity(feature.len() + 1);
    seeded.push(0xA5);
    seeded.extend_from_slice(feature.as_bytes());
    let h2 = fnv1a64(&seeded);
    let bucket = (h1 as usize) % dim;
    let sign = if (h2 & 1) == 0 { 1.0f32 } else { -1.0f32 };
    (bucket, sign)
}

fn collect_feature_counts(text: &str) -> HashMap<String, (u32, f32)> {
    let words = extract_folded_words(text);
    let mut counts: HashMap<String, (u32, f32)> = HashMap::new();

    for word in &words {
        let entry = counts.entry(format!("w:{word}")).or_insert((0, 2.5));
        entry.0 = entry.0.saturating_add(1);

        let chars: Vec<char> = word.chars().collect();
        if chars.len() >= 5 {
            let stem: String = chars[..5].iter().collect();
            let stem_entry = counts.entry(format!("p:{stem}")).or_insert((0, 1.4));
            stem_entry.0 = stem_entry.0.saturating_add(1);
        }

        if chars.len() >= 3 {
            let mut padded = Vec::with_capacity(chars.len() + 2);
            padded.push('^');
            padded.extend_from_slice(&chars);
            padded.push('$');
            for gram in padded.windows(3) {
                let g: String = gram.iter().collect();
                let gram_entry = counts.entry(format!("g:{g}")).or_insert((0, 0.7));
                gram_entry.0 = gram_entry.0.saturating_add(1);
            }
        }
    }

    for pair in words.windows(2) {
        let bigram = format!("b:{}_{}", pair[0], pair[1]);
        let entry = counts.entry(bigram).or_insert((0, 1.5));
        entry.0 = entry.0.saturating_add(1);
    }

    counts
}

fn compute_bucket_idf(chunk_texts: &[&str], dim: usize) -> Vec<f32> {
    let total_docs = chunk_texts.len().max(1) as f32;
    let mut doc_freq = vec![0u32; dim];

    for text in chunk_texts {
        let features = collect_feature_counts(text);
        let mut seen = vec![false; dim];
        for feature in features.keys() {
            let (bucket, _) = hash_feature_bucket(feature, dim);
            if !seen[bucket] {
                seen[bucket] = true;
                doc_freq[bucket] = doc_freq[bucket].saturating_add(1);
            }
        }
    }

    doc_freq
        .into_iter()
        .map(|df| ((total_docs + 1.0) / (df as f32 + 1.0)).ln() + 1.0)
        .collect()
}

/// Computes a deterministic L2-normalized bag-of-word-and-char-n-gram TF-IDF vector for `text`.
pub fn embed_local_text(text: &str, idf: &[f32]) -> Vec<f32> {
    let dim = if idf.is_empty() {
        LOCAL_EMBEDDING_DIM
    } else {
        idf.len()
    };
    let mut vec = vec![0.0f32; dim];
    let features = collect_feature_counts(text);
    for (feature, (count, kind_weight)) in features {
        let (bucket, sign) = hash_feature_bucket(&feature, dim);
        let tf = 1.0 + (count as f32).ln();
        let idf_weight = idf.get(bucket).copied().unwrap_or(1.0);
        vec[bucket] += sign * tf * kind_weight * idf_weight;
    }
    normalize(&mut vec);
    vec
}

fn openai_embeddings_endpoint(cfg: &PersistedAiConfig) -> Option<(String, String, String)> {
    if cfg.provider != AiProviderKind::Openai {
        return None;
    }
    let model = cfg.model.trim();
    if model.is_empty() || !model.to_ascii_lowercase().contains("embed") {
        return None;
    }
    let base = cfg.base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return None;
    }
    let endpoint = if base.ends_with("/embeddings") {
        base.to_owned()
    } else if base.ends_with("/v1") {
        format!("{base}/embeddings")
    } else {
        format!("{base}/v1/embeddings")
    };
    Some((endpoint, model.to_owned(), cfg.api_key.trim().to_owned()))
}

async fn try_openai_embeddings(
    cfg: &PersistedAiConfig,
    inputs: &[String],
) -> Option<PrecomputedEmbeddings> {
    let (endpoint, model, api_key) = openai_embeddings_endpoint(cfg)?;
    if inputs.is_empty() {
        return None;
    }
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_millis(EMBEDDING_HTTP_TIMEOUT_MS))
        .build()
        .ok()?;

    let mut all_vectors: Vec<Vec<f32>> = Vec::with_capacity(inputs.len());
    for batch in inputs.chunks(64) {
        let payload = serde_json::json!({
            "model": model,
            "input": batch,
        });
        let req_body = serde_json::to_vec(&payload).ok()?;
        let mut req = client
            .post(&endpoint)
            .header("Content-Type", "application/json")
            .body(req_body);
        if !api_key.is_empty() {
            req = req.header("Authorization", format!("Bearer {api_key}"));
        }
        let mut resp = req.send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let mut body = Vec::new();
        while let Some(chunk) = resp.chunk().await.ok()? {
            if body.len().saturating_add(chunk.len()) > MAX_EMBEDDING_RESPONSE_BYTES {
                return None;
            }
            body.extend_from_slice(&chunk);
        }
        let parsed: serde_json::Value = serde_json::from_slice(&body).ok()?;
        let data = parsed.get("data")?.as_array()?;
        if data.len() != batch.len() {
            return None;
        }
        let mut indexed_rows: Vec<(usize, Vec<f32>)> = Vec::with_capacity(data.len());
        for (fallback_idx, item) in data.iter().enumerate() {
            let idx = item
                .get("index")
                .and_then(serde_json::Value::as_u64)
                .and_then(|v| usize::try_from(v).ok())
                .unwrap_or(fallback_idx);
            let raw_vec = item.get("embedding")?.as_array()?;
            if raw_vec.is_empty() || raw_vec.len() > 4096 {
                return None;
            }
            let mut vec: Vec<f32> = Vec::with_capacity(raw_vec.len());
            for elem in raw_vec {
                let f = elem.as_f64()? as f32;
                if !f.is_finite() {
                    return None;
                }
                vec.push(f);
            }
            normalize(&mut vec);
            indexed_rows.push((idx, vec));
        }
        indexed_rows.sort_by_key(|(idx, _)| *idx);
        for (_, vec) in indexed_rows {
            all_vectors.push(vec);
        }
    }

    Some((format!("openai:{model}"), all_vectors))
}

fn load_semantic_meta(vault_root_norm: &str) -> Option<SemanticIndexMeta> {
    let resolved = resolve_entry(vault_root_norm, SEMANTIC_META_REL_PATH).ok()?;
    let raw = fs::read_to_string(&resolved.abs).ok()?;
    serde_json::from_str::<SemanticIndexMeta>(&raw).ok()
}

fn load_semantic_index_from_disk(
    vault_root: &str,
) -> Result<Option<(VectorIndex, SemanticIndexMeta)>, String> {
    let (canonical_root, root_norm) = canonical_vault_root(vault_root)?;
    let Some(meta) = load_semantic_meta(&root_norm) else {
        return Ok(None);
    };
    let index_resolved = resolve_entry(&root_norm, SEMANTIC_INDEX_REL_PATH)?;
    if !index_resolved.abs.is_file() {
        return Ok(None);
    }
    let canonical_index =
        fs::canonicalize(&index_resolved.abs).map_err(|e| io_err(&e, SEMANTIC_INDEX_REL_PATH))?;
    if !canonical_index.starts_with(&canonical_root) {
        return Err("EINVAL: semantic index escapes active vault root".to_owned());
    }
    let bytes = fs::read(&canonical_index).map_err(|e| io_err(&e, SEMANTIC_INDEX_REL_PATH))?;
    let Some(mut index) = VectorIndex::load(&bytes, &meta.model_id) else {
        return Ok(None);
    };
    if index.calibration().is_empty()
        && let Some(ref cal_raw) = meta.calibration_json
        && let Ok(brulion_qtjson::Value::Object(obj)) = brulion_qtjson::parse(cal_raw.as_bytes())
    {
        let cal = Calibration::from_json(&obj);
        if !cal.is_empty() {
            index.set_calibration(cal);
        }
    }
    Ok(Some((index, meta)))
}

fn persist_semantic_index(
    vault_root: &str,
    index: &VectorIndex,
    meta: &SemanticIndexMeta,
) -> Result<(), String> {
    let (canonical_root, root_norm) = canonical_vault_root(vault_root)?;
    let index_resolved = resolve_entry(&root_norm, SEMANTIC_INDEX_REL_PATH)?;
    ensure_parent_within_canonical(&index_resolved.abs, &canonical_root)?;
    let bytes = index.save(&meta.model_id);
    write_bytes_atomic(&index_resolved.abs, &bytes)?;

    let meta_resolved = resolve_entry(&root_norm, SEMANTIC_META_REL_PATH)?;
    ensure_parent_within_canonical(&meta_resolved.abs, &canonical_root)?;
    let meta_json = serde_json::to_string_pretty(meta)
        .map_err(|e| format!("Cannot serialize semantic metadata: {e}"))?;
    write_bytes_atomic(&meta_resolved.abs, meta_json.as_bytes())?;
    Ok(())
}

fn engine_label_for_model(model_id: &str) -> &'static str {
    if model_id.starts_with("llama-gguf:") {
        "llama-gguf-e5"
    } else if model_id.starts_with("openai:") {
        "openai-embeddings"
    } else {
        "local-fallback"
    }
}

/// Inspects the active vault's persisted semantic vector index under `.brulion/state/`.
pub fn semantic_status_blocking(vault_root: &str) -> Result<SemanticStatusDto, String> {
    match load_semantic_index_from_disk(vault_root)? {
        Some((index, meta)) => {
            let calibrated = !index.calibration().is_empty();
            let engine = engine_label_for_model(&meta.model_id).to_owned();
            Ok(SemanticStatusDto {
                indexed_notes: index.len(),
                indexed_chunks: index.chunk_count(),
                last_indexed_at: Some(meta.last_indexed_at),
                vector_dim: index.dimension(),
                available: true,
                engine,
                model_id: meta.model_id,
                calibrated,
                model_downloaded: false,
                runtime_available: false,
                download_status: "missing".to_owned(),
                download_percent: 0,
                model_bytes: 0,
                received_bytes: 0,
            })
        }
        None => Ok(SemanticStatusDto {
            indexed_notes: 0,
            indexed_chunks: 0,
            last_indexed_at: None,
            vector_dim: 0,
            available: true,
            engine: "local-fallback".to_owned(),
            model_id: String::new(),
            calibrated: false,
            model_downloaded: false,
            runtime_available: false,
            download_status: "missing".to_owned(),
            download_percent: 0,
            model_bytes: 0,
            received_bytes: 0,
        }),
    }
}

/// Chunks every non-encrypted markdown note via `brulion_semantic::chunk_note`, computes local
/// normalized bag-of-n-grams + TF-IDF embeddings (or uses supplied precomputed vectors from an
/// OpenAI-compatible embedding provider), and saves the resulting `VectorIndex` into
/// `.brulion/state/semantic-index.bin`.
pub fn semantic_reindex_blocking(
    vault_root: &str,
    precomputed: Option<PrecomputedEmbeddings>,
) -> Result<SemanticReindexResultDto, String> {
    let started = Instant::now();
    let notes = collect_indexable_notes(vault_root)?;

    let mut per_note_chunks: Vec<NoteChunksEntry> = Vec::with_capacity(notes.len());
    let mut total_chunks = 0usize;
    for note in notes {
        let mut chunks = chunk_note(&note.title, &note.clean_content, DEFAULT_CHUNK_WORDS);
        chunks.truncate(MAX_CHUNKS_PER_NOTE);
        total_chunks += chunks.len();
        per_note_chunks.push((note, chunks));
    }

    let (model_id, idf, mut index) = match precomputed {
        Some((remote_model, vectors)) if vectors.len() == total_chunks && !vectors.is_empty() => {
            let dim = vectors[0].len();
            let mut idx = VectorIndex::new(dim);
            let mut cursor = 0usize;
            for (note, chunks) in &per_note_chunks {
                let end = cursor + chunks.len();
                let slice = &vectors[cursor..end];
                cursor = end;
                let key = note_key(&note.title, &note.clean_content);
                idx.set(&note.path, chunks, slice, key);
            }
            (remote_model, Vec::new(), idx)
        }
        _ => {
            let all_texts: Vec<&str> = per_note_chunks
                .iter()
                .flat_map(|(_, chunks)| chunks.iter().map(|c| c.text.as_str()))
                .collect();
            let idf = compute_bucket_idf(&all_texts, LOCAL_EMBEDDING_DIM);
            let mut idx = VectorIndex::new(LOCAL_EMBEDDING_DIM);
            for (note, chunks) in &per_note_chunks {
                let vectors: Vec<Vec<f32>> = chunks
                    .iter()
                    .map(|c| embed_local_text(&c.text, &idf))
                    .collect();
                let key = note_key(&note.title, &note.clean_content);
                idx.set(&note.path, chunks, &vectors, key);
            }
            (LOCAL_EMBEDDING_MODEL_ID.to_owned(), idf, idx)
        }
    };

    // Estimate cross-lingual PL<->EN calibration whenever a known E5 GGUF model produced the vectors.
    let mut calibration_json = None;
    if let Some(raw_model_id) = model_id.strip_prefix("llama-gguf:") {
        let qmean = query_mean_of(raw_model_id);
        if !qmean.is_empty() && qmean.len() == index.dimension() {
            let cal = index.estimate_calibration(&qmean);
            if !cal.is_empty() {
                let obj = cal.to_json();
                calibration_json = Some(brulion_qtjson::to_json(
                    &brulion_qtjson::Value::Object(obj),
                    brulion_qtjson::JsonFormat::Compact,
                ));
                index.set_calibration(cal);
            }
        }
    }

    let indexed_notes = index.len();
    let indexed_chunks = index.chunk_count();
    let meta = SemanticIndexMeta {
        model_id,
        last_indexed_at: current_local_timestamp_string(),
        idf,
        calibration_json,
    };
    persist_semantic_index(vault_root, &index, &meta)?;

    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    Ok(SemanticReindexResultDto {
        ok: true,
        indexed_notes,
        indexed_chunks,
        elapsed_ms,
    })
}

/// Runs hybrid semantic + lexical full-text search over `vault_root` using
/// `brulion_semantic::VectorIndex` and `brulion_semantic::fusion::hybrid_search`.
pub fn semantic_search_blocking(
    vault_root: &str,
    query: &str,
    limit: Option<usize>,
    remote_query_vector: Option<Vec<f32>>,
) -> Result<SemanticSearchResultDto, String> {
    let trimmed = query.trim();
    let max_hits = limit
        .unwrap_or(DEFAULT_SEMANTIC_LIMIT)
        .clamp(1, MAX_SEMANTIC_LIMIT);

    let loaded = match load_semantic_index_from_disk(vault_root)? {
        Some(pair) => pair,
        None => {
            semantic_reindex_blocking(vault_root, None)?;
            match load_semantic_index_from_disk(vault_root)? {
                Some(pair) => pair,
                None => {
                    return Ok(SemanticSearchResultDto {
                        query: trimmed.to_owned(),
                        hits: Vec::new(),
                        indexed_chunks: 0,
                    });
                }
            }
        }
    };
    let (index, meta) = loaded;
    let indexed_chunks = index.chunk_count();

    if trimmed.is_empty() || indexed_chunks == 0 {
        return Ok(SemanticSearchResultDto {
            query: trimmed.to_owned(),
            hits: Vec::new(),
            indexed_chunks,
        });
    }

    let notes = collect_indexable_notes(vault_root)?;
    let mut note_map: HashMap<String, VaultNoteSnapshot> = HashMap::with_capacity(notes.len());
    let mut lexical_index = SearchIndex::new();
    for note in notes {
        lexical_index.set(&note.path, &note.title, &[] as &[&str], &note.clean_content);
        note_map.insert(note.path.clone(), note);
    }

    let lexical_raw_hits = lexical_index.search(trimmed, max_hits.saturating_mul(3).max(40));
    let max_lexical = lexical_raw_hits
        .iter()
        .map(|h| h.score)
        .fold(0.0f64, f64::max);
    let mut lexical_norm_map: HashMap<String, f64> = HashMap::with_capacity(lexical_raw_hits.len());
    let lexical_scored: Vec<ScoredId> = lexical_raw_hits
        .into_iter()
        .map(|h| {
            let norm = if max_lexical > 0.0 {
                (h.score / max_lexical).clamp(0.0, 1.0)
            } else {
                0.0
            };
            lexical_norm_map.insert(h.id.clone(), norm);
            ScoredId::new(&h.id, h.score)
        })
        .collect();

    let query_vec: Option<Vec<f32>> = match remote_query_vector {
        Some(v) if v.len() == index.dimension() => Some(v),
        Some(_) => None,
        None if (meta.model_id.is_empty() || meta.model_id == LOCAL_EMBEDDING_MODEL_ID)
            && index.dimension() == LOCAL_EMBEDDING_DIM =>
        {
            Some(embed_local_text(trimmed, &meta.idf))
        }
        None => None,
    };

    let semantic_limit = max_hits.saturating_mul(3).max(40);
    let use_calibrated = !index.calibration().is_empty() && index.calibration().applies_to(trimmed);
    let raw_sem_hits = match query_vec.as_deref() {
        Some(qv) => index.search(qv, semantic_limit, use_calibrated),
        None => Vec::new(),
    };
    let sem_score_map: HashMap<String, f64> = raw_sem_hits
        .into_iter()
        .map(|h| (h.id, f64::from(h.score)))
        .collect();

    let fused = hybrid_search(
        &lexical_scored,
        &index,
        query_vec.as_deref().unwrap_or(&[]),
        use_calibrated,
        semantic_limit,
    );
    let mut hits: Vec<SemanticHitDto> = Vec::with_capacity(max_hits);

    for hit in fused {
        let raw_sem = sem_score_map.get(&hit.id).copied().unwrap_or(0.0);
        let lex_score = lexical_norm_map.get(&hit.id).copied().unwrap_or(0.0);
        if !hit.lexical && raw_sem <= 0.02 {
            continue;
        }
        let Some(note) = note_map.get(&hit.id) else {
            continue;
        };
        let line = usize::try_from(hit.line.max(0)).unwrap_or(0);
        let snippet = passage_excerpt(&note.clean_content, line, 220);
        let fallback_snippet = if snippet.is_empty() {
            note.title.clone()
        } else {
            snippet
        };
        hits.push(SemanticHitDto {
            page_id: note.path.clone(),
            path: note.path.clone(),
            title: note.title.clone(),
            snippet: fallback_snippet,
            score: hit.score.clamp(0.0, 1.0),
            semantic_score: raw_sem.clamp(0.0, 1.0),
            lexical_score: lex_score,
        });
        if hits.len() >= max_hits {
            break;
        }
    }

    Ok(SemanticSearchResultDto {
        query: trimmed.to_owned(),
        hits,
        indexed_chunks,
    })
}

// ---------------------------------------------------------------------------
// Tauri Commands (9 native commands registered in `lib.rs`)
// ---------------------------------------------------------------------------

/// Inspects a PDF attachment inside the active vault and returns its outline and annotations.
#[tauri::command]
pub async fn pdf_inspect<R: Runtime>(
    app: AppHandle<R>,
    relative_path: String,
) -> Result<PdfInspectResultDto, String> {
    let vault_root = active_vault_root(&app)?;
    tauri::async_runtime::spawn_blocking(move || pdf_inspect_blocking(&vault_root, &relative_path))
        .await
        .map_err(|e| format!("PDF inspect worker failed: {e}"))?
}

/// Appends a real incremental PDF note annotation to a vault PDF attachment.
#[tauri::command]
pub async fn pdf_add_annotation<R: Runtime>(
    app: AppHandle<R>,
    relative_path: String,
    page: u32,
    text: String,
    author: Option<String>,
) -> Result<PdfAddAnnotationResultDto, String> {
    let vault_root = active_vault_root(&app)?;
    let vault_for_work = vault_root.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        pdf_add_annotation_blocking(
            &vault_for_work,
            &relative_path,
            page,
            &text,
            author.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("PDF annotation worker failed: {e}"))??;

    refresh_backend_and_emit(&app, vault_root).await?;
    Ok(result)
}

/// Inspects an audio/video attachment, parsing optional `#t=` timestamps and finding any paired
/// transcript in the active vault.
#[tauri::command]
pub async fn media_inspect<R: Runtime>(
    app: AppHandle<R>,
    relative_path: String,
    fragment: Option<String>,
) -> Result<MediaInspectResultDto, String> {
    let vault_root = active_vault_root(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        media_inspect_blocking(&vault_root, &relative_path, fragment.as_deref())
    })
    .await
    .map_err(|e| format!("Media inspect worker failed: {e}"))?
}

/// Saves a formatted transcript block under the recording reference in `page_id` via
/// `brulion-media::transcript`, refreshes `AppBackend`, and emits `vault.changed`.
#[tauri::command]
pub async fn media_save_transcript<R: Runtime>(
    app: AppHandle<R>,
    relative_path: String,
    page_id: String,
    transcript_text: String,
    timestamp_seconds: Option<f64>,
) -> Result<MediaSaveTranscriptResultDto, String> {
    let vault_root = active_vault_root(&app)?;
    let vault_for_work = vault_root.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        media_save_transcript_blocking(
            &vault_for_work,
            &relative_path,
            &page_id,
            &transcript_text,
            timestamp_seconds,
        )
    })
    .await
    .map_err(|e| format!("Media transcript worker failed: {e}"))??;

    refresh_backend_and_emit(&app, vault_root).await?;
    Ok(result)
}

/// Validates and downloads a public web image into `assets/` (blocking private/loopback SSRF
/// hosts and non-image payloads via `brulion-webpicture`), refreshes `AppBackend`, and emits
/// `vault.changed`.
#[tauri::command]
pub async fn webpicture_download<R: Runtime>(
    app: AppHandle<R>,
    url: String,
    target_name: Option<String>,
    insert_into_page_id: Option<String>,
) -> Result<WebPictureDownloadResultDto, String> {
    let vault_root = active_vault_root(&app)?;
    let (final_url, data) = download_webpicture_bytes(&url).await?;

    let vault_for_work = vault_root.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        save_webpicture_to_vault_blocking(
            &vault_for_work,
            &final_url,
            &data,
            target_name.as_deref(),
            insert_into_page_id.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("Web picture save worker failed: {e}"))??;

    refresh_backend_and_emit(&app, vault_root).await?;
    Ok(result)
}

/// Builds a multi-page scanned PDF from JPEG images via `brulion-docscan`, saves it under
/// `assets/`, optionally appends its embed into a note, refreshes `AppBackend`, and emits
/// `vault.changed`.
#[tauri::command]
pub async fn docscan_to_pdf<R: Runtime>(
    app: AppHandle<R>,
    source_image_paths: Vec<String>,
    output_name: Option<String>,
    insert_into_page_id: Option<String>,
) -> Result<DocScanToPdfResultDto, String> {
    let vault_root = active_vault_root(&app)?;
    let vault_for_work = vault_root.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        docscan_to_pdf_blocking(
            &vault_for_work,
            &source_image_paths,
            output_name.as_deref(),
            insert_into_page_id.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("DocScan worker failed: {e}"))??;

    refresh_backend_and_emit(&app, vault_root).await?;
    Ok(result)
}

async fn try_local_e5_gguf_embeddings<R: Runtime>(
    app: &AppHandle<R>,
    ai_cfg: &PersistedAiConfig,
    inputs: &[String],
    is_query: bool,
) -> Option<PrecomputedEmbeddings> {
    if inputs.is_empty() {
        return None;
    }
    let dir = models_dir_for(app, ModelKind::Semantic).ok()?;
    let model = semantic_model("multilingual-e5-small")?;
    if !is_model_installed(&dir, model) {
        return None;
    }
    let model_path = dir.join(&model.file.name);
    let explicit_rt =
        (!ai_cfg.local_runtime_path.is_empty()).then_some(ai_cfg.local_runtime_path.as_str());
    let app_bin = app_bin_dir(app);
    let runtime = app.state::<LocalLlamaRuntime>();
    let endpoint = runtime
        .ensure_embedding_server(&model.id, &model_path, explicit_rt, app_bin.as_deref())
        .await
        .ok()?;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_millis(EMBEDDING_HTTP_TIMEOUT_MS.max(60_000)))
        .build()
        .ok()?;
    let url = format!("{}/embeddings", endpoint.base_url);
    let prefix = if is_query { "query: " } else { "passage: " };

    let mut all_vectors: Vec<Vec<f32>> = Vec::with_capacity(inputs.len());
    for batch in inputs.chunks(32) {
        let prefixed: Vec<String> = batch.iter().map(|text| format!("{prefix}{text}")).collect();
        let payload = serde_json::json!({
            "model": endpoint.model_id,
            "input": prefixed,
        });
        let resp = client
            .post(&url)
            .header("Authorization", format!("Bearer {}", endpoint.api_key))
            .header("Content-Type", "application/json")
            .body(payload.to_string())
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let body = resp.bytes().await.ok()?;
        let parsed: serde_json::Value = serde_json::from_slice(&body).ok()?;
        let rows = parsed.get("data")?.as_array()?;
        if rows.len() != batch.len() {
            return None;
        }
        let mut indexed_rows: Vec<(usize, Vec<f32>)> = Vec::with_capacity(rows.len());
        for (pos, row) in rows.iter().enumerate() {
            let idx = row
                .get("index")
                .and_then(serde_json::Value::as_u64)
                .map(|n| n as usize)
                .unwrap_or(pos);
            let emb = row.get("embedding")?.as_array()?;
            if emb.is_empty() {
                return None;
            }
            let mut vec = Vec::with_capacity(emb.len());
            for elem in emb {
                let f = elem.as_f64()? as f32;
                if !f.is_finite() {
                    return None;
                }
                vec.push(f);
            }
            normalize(&mut vec);
            indexed_rows.push((idx, vec));
        }
        indexed_rows.sort_by_key(|(idx, _)| *idx);
        for (_, vec) in indexed_rows {
            all_vectors.push(vec);
        }
    }
    Some((format!("llama-gguf:{}", model.id), all_vectors))
}

pub fn build_semantic_models_status<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<SemanticModelsStatusDto, String> {
    let dir = models_dir_for(app, ModelKind::Semantic)?;
    let app_bin = app_bin_dir(app);
    let ai_cfg = {
        let state = app.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend.ai_config()
    };
    let explicit_rt =
        (!ai_cfg.local_runtime_path.is_empty()).then_some(ai_cfg.local_runtime_path.as_str());
    let runtime_bin = find_llama_binary(
        explicit_rt,
        app_bin.as_deref(),
        &["llama-server", "brulion-llama-server"],
    );
    let dl = &app.state::<LocalLlamaRuntime>().downloads;

    let models = semantic_models()
        .iter()
        .map(|m| {
            let installed = is_model_installed(&dir, m);
            let total = m.bytes().max(0) as u64;
            let received = model_received_bytes(&dir, m);
            let job = dl.snapshot(ModelKind::Semantic, &m.id);
            let (status, percent, err) = if let Some(j) = job {
                (j.status, j.percent, j.error)
            } else if installed {
                ("ready".to_owned(), 100, None)
            } else if received > 0 {
                let pct = received
                    .saturating_mul(100)
                    .checked_div(total)
                    .map_or(0, |v| v.min(100) as u8);
                ("paused".to_owned(), pct, None)
            } else {
                ("missing".to_owned(), 0, None)
            };
            SemanticModelInfoDto {
                id: m.id.clone(),
                name: m.name.clone(),
                label: m.label.clone(),
                file_name: m.file.name.clone(),
                bytes: total,
                received_bytes: received,
                installed,
                status,
                percent,
                license: m.license.clone(),
                error: err,
            }
        })
        .collect();

    Ok(SemanticModelsStatusDto {
        runtime_available: runtime_bin.is_some(),
        runtime_path: runtime_bin.map(|p| p.to_string_lossy().into_owned()),
        models_dir: dir.to_string_lossy().into_owned(),
        models,
    })
}

#[tauri::command]
pub async fn semantic_models_status<R: Runtime>(
    app: AppHandle<R>,
) -> Result<SemanticModelsStatusDto, String> {
    build_semantic_models_status(&app)
}

#[tauri::command]
pub async fn semantic_model_download<R: Runtime>(
    app: AppHandle<R>,
    model_id: Option<String>,
) -> Result<LocalModelProgressDto, String> {
    let dir = models_dir_for(&app, ModelKind::Semantic)?;
    let wanted = model_id
        .as_deref()
        .unwrap_or("multilingual-e5-small")
        .trim();
    let model = semantic_model(if wanted.is_empty() {
        "multilingual-e5-small"
    } else {
        wanted
    })
    .ok_or_else(|| format!("Unknown semantic embedding model: {wanted}"))?
    .clone();
    let runtime = app.state::<LocalLlamaRuntime>();
    runtime
        .downloads
        .start_download(app.clone(), ModelKind::Semantic, dir, model)
}

#[tauri::command]
pub async fn semantic_model_pause<R: Runtime>(
    app: AppHandle<R>,
    model_id: Option<String>,
) -> Result<bool, String> {
    let wanted = model_id
        .as_deref()
        .unwrap_or("multilingual-e5-small")
        .trim();
    let runtime = app.state::<LocalLlamaRuntime>();
    Ok(runtime.downloads.pause(
        ModelKind::Semantic,
        if wanted.is_empty() {
            "multilingual-e5-small"
        } else {
            wanted
        },
    ))
}

#[tauri::command]
pub async fn semantic_model_delete<R: Runtime>(
    app: AppHandle<R>,
    model_id: Option<String>,
) -> Result<SemanticModelsStatusDto, String> {
    let dir = models_dir_for(&app, ModelKind::Semantic)?;
    let wanted = model_id
        .as_deref()
        .unwrap_or("multilingual-e5-small")
        .trim();
    let id = if wanted.is_empty() {
        "multilingual-e5-small"
    } else {
        wanted
    };
    let runtime = app.state::<LocalLlamaRuntime>();
    runtime.downloads.cancel_and_remove(ModelKind::Semantic, id);
    if let Some(m) = semantic_model(id) {
        delete_curated_model_files(&dir, m, semantic_models())?;
    }
    build_semantic_models_status(&app)
}

/// Returns status metadata for the active vault's local semantic index, enriched with on-device
/// `multilingual-e5-small` GGUF download & `llama.cpp` runtime availability.
#[tauri::command]
pub async fn semantic_status<R: Runtime>(app: AppHandle<R>) -> Result<SemanticStatusDto, String> {
    let vault_root = active_vault_root(&app)?;
    let models_status = build_semantic_models_status(&app).ok();
    let mut dto =
        tauri::async_runtime::spawn_blocking(move || semantic_status_blocking(&vault_root))
            .await
            .map_err(|e| format!("Semantic status worker failed: {e}"))??;
    if let Some(ms) = models_status {
        dto.runtime_available = ms.runtime_available;
        if let Some(e5) = ms.models.first() {
            dto.model_downloaded = e5.installed;
            dto.download_status = e5.status.clone();
            dto.download_percent = e5.percent;
            dto.model_bytes = e5.bytes;
            dto.received_bytes = e5.received_bytes;
        }
    }
    Ok(dto)
}

/// Rebuilds the active vault's `brulion-semantic::VectorIndex` over all non-encrypted notes,
/// preferring on-device `multilingual-e5-small` GGUF neural embeddings via `llama.cpp` (with
/// cross-lingual PL↔EN calibration), then optional OpenAI-compatible embeddings, then local fallback.
#[tauri::command]
pub async fn semantic_reindex<R: Runtime>(
    app: AppHandle<R>,
) -> Result<SemanticReindexResultDto, String> {
    let (vault_root, ai_cfg) = active_vault_and_ai_config(&app)?;
    let has_e5 = models_dir_for(&app, ModelKind::Semantic)
        .ok()
        .and_then(|dir| {
            semantic_model("multilingual-e5-small").map(|m| is_model_installed(&dir, m))
        })
        .unwrap_or(false);
    let has_openai = openai_embeddings_endpoint(&ai_cfg).is_some();

    let precomputed = if has_e5 || has_openai {
        let root_for_collect = vault_root.clone();
        let chunk_inputs = tauri::async_runtime::spawn_blocking(move || {
            let notes = collect_indexable_notes(&root_for_collect)?;
            let mut texts = Vec::new();
            for note in notes {
                let mut chunks = chunk_note(&note.title, &note.clean_content, DEFAULT_CHUNK_WORDS);
                chunks.truncate(MAX_CHUNKS_PER_NOTE);
                for chunk in chunks {
                    texts.push(chunk.text);
                }
            }
            Ok::<Vec<String>, String>(texts)
        })
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();

        if has_e5 {
            match try_local_e5_gguf_embeddings(&app, &ai_cfg, &chunk_inputs, false).await {
                Some(e5_vecs) => Some(e5_vecs),
                None if has_openai => try_openai_embeddings(&ai_cfg, &chunk_inputs).await,
                None => None,
            }
        } else {
            try_openai_embeddings(&ai_cfg, &chunk_inputs).await
        }
    } else {
        None
    };

    tauri::async_runtime::spawn_blocking(move || {
        semantic_reindex_blocking(&vault_root, precomputed)
    })
    .await
    .map_err(|e| format!("Semantic reindex worker failed: {e}"))?
}

/// Executes hybrid semantic + lexical search over the active vault using on-device E5 neural
/// embeddings (calibrated cross-lingually) when indexed with E5 GGUF, OpenAI embeddings when
/// indexed with OpenAI, or local fallback otherwise.
#[tauri::command]
pub async fn semantic_search<R: Runtime>(
    app: AppHandle<R>,
    query: String,
    limit: Option<usize>,
) -> Result<SemanticSearchResultDto, String> {
    let (vault_root, ai_cfg) = active_vault_and_ai_config(&app)?;
    let trimmed = query.trim().to_owned();

    let remote_query_vec = if !trimmed.is_empty() {
        let root_for_meta = vault_root.clone();
        let model_id = tauri::async_runtime::spawn_blocking(move || {
            let root_norm = normalize_root_str(&root_for_meta);
            load_semantic_meta(&root_norm).map(|meta| meta.model_id)
        })
        .await
        .ok()
        .flatten()
        .unwrap_or_default();

        if model_id.starts_with("llama-gguf:") {
            try_local_e5_gguf_embeddings(&app, &ai_cfg, std::slice::from_ref(&trimmed), true)
                .await
                .and_then(|(_, mut vecs)| vecs.pop())
        } else if model_id.starts_with("openai:") && openai_embeddings_endpoint(&ai_cfg).is_some() {
            try_openai_embeddings(&ai_cfg, std::slice::from_ref(&trimmed))
                .await
                .and_then(|(_, mut vecs)| vecs.pop())
        } else {
            None
        }
    } else {
        None
    };

    tauri::async_runtime::spawn_blocking(move || {
        semantic_search_blocking(&vault_root, &trimmed, limit, remote_query_vec)
    })
    .await
    .map_err(|e| format!("Semantic search worker failed: {e}"))?
}

// ---------------------------------------------------------------------------
// Unit Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    type NoteWriteHook = Box<dyn FnMut(&Path)>;

    thread_local! {
        /// Called by `before_note_write` (each test runs on a thread of its own).
        pub(super) static BEFORE_NOTE_WRITE: RefCell<Option<NoteWriteHook>> =
            const { RefCell::new(None) };
    }

    /// Installs a `before_note_write` hook for the current thread until dropped.
    struct NoteWriteHookGuard;

    impl NoteWriteHookGuard {
        fn install(hook: impl FnMut(&Path) + 'static) -> Self {
            BEFORE_NOTE_WRITE.with(|h| *h.borrow_mut() = Some(Box::new(hook)));
            Self
        }
    }

    impl Drop for NoteWriteHookGuard {
        fn drop(&mut self) {
            BEFORE_NOTE_WRITE.with(|h| *h.borrow_mut() = None);
        }
    }

    fn minimal_jpeg(width: u16, height: u16) -> Vec<u8> {
        let mut bytes = vec![
            0xFF, 0xD8, // SOI
            0xFF, 0xC0, // SOF0
            0x00, 0x11, // length = 17 (8 + 3*3)
            0x08, // precision = 8 bits
        ];
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.push(0x03); // 3 components (RGB/YCbCr)
        bytes.extend_from_slice(&[0x01, 0x11, 0x00, 0x02, 0x11, 0x00, 0x03, 0x11, 0x00]);
        bytes.extend_from_slice(&[0xFF, 0xD9]); // EOI
        bytes
    }

    fn minimal_png() -> Vec<u8> {
        vec![
            0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H',
            b'D', b'R', 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00,
            0x00,
        ]
    }

    #[test]
    fn pdf_outline_and_docscan_jpeg_to_pdf_round_trip() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().to_string_lossy().into_owned();
        fs::create_dir_all(dir.path().join("assets")).expect("create assets");

        let jpeg_path = dir.path().join("assets").join("page1.jpg");
        let jpeg_bytes = minimal_jpeg(1200, 1600);
        let info = jpeg_info(&jpeg_bytes).expect("minimal jpeg must parse");
        assert_eq!(info.width, 1200);
        assert_eq!(info.height, 1600);
        fs::write(&jpeg_path, &jpeg_bytes).expect("write jpeg");

        let scanned = docscan_to_pdf_blocking(
            &root,
            &["assets/page1.jpg".to_owned(), "assets/page1.jpg".to_owned()],
            Some("receipt-scan"),
            None,
        )
        .expect("docscan_to_pdf must succeed");
        assert!(scanned.ok);
        assert_eq!(scanned.page_count, 2);
        assert_eq!(scanned.saved_path, "assets/receipt-scan.pdf");
        assert_eq!(scanned.markdown_embed, "![[assets/receipt-scan.pdf]]");

        let pdf_abs = dir.path().join(&scanned.saved_path);
        let pdf_bytes = fs::read(&pdf_abs).expect("read generated pdf");
        assert!(pdf_bytes.starts_with(b"%PDF-"));

        let initial_outline = read_outline(&pdf_bytes, &PdfLimits::default());
        assert!(initial_outline.is_empty());

        let inspected =
            pdf_inspect_blocking(&root, &scanned.saved_path).expect("pdf_inspect on scanned pdf");
        assert_eq!(inspected.path, "assets/receipt-scan.pdf");
        assert_eq!(inspected.size_bytes, pdf_bytes.len() as u64);
        assert!(inspected.annotations.is_empty());

        let added = pdf_add_annotation_blocking(
            &root,
            &scanned.saved_path,
            2,
            "Sprawdzić sumę na drugiej stronie",
            Some("Jan"),
        )
        .expect("pdf_add_annotation must succeed");
        assert!(added.ok);
        assert_eq!(added.annotations_count, 1);

        let inspected_after =
            pdf_inspect_blocking(&root, &scanned.saved_path).expect("pdf_inspect after annotation");
        assert_eq!(inspected_after.annotations.len(), 1);
        assert_eq!(inspected_after.annotations[0].page, 2);
        assert_eq!(
            inspected_after.annotations[0].text,
            "Sprawdzić sumę na drugiej stronie"
        );
        assert_eq!(inspected_after.annotations[0].author, "Jan");

        // Path traversal must be rejected strictly.
        let escape = pdf_inspect_blocking(&root, "../outside.pdf");
        assert!(escape.is_err());
    }

    #[test]
    fn media_time_fragment_parsing_and_formatting() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().to_string_lossy().into_owned();
        fs::create_dir_all(dir.path().join("assets")).expect("create assets");
        fs::create_dir_all(dir.path().join("pages")).expect("create pages");

        fs::write(dir.path().join("assets").join("standup.m4a"), b"fake-audio")
            .expect("write audio");
        fs::write(dir.path().join("assets").join("demo.mp4"), b"fake-video").expect("write video");
        fs::write(
            dir.path().join("pages").join("Meeting.md"),
            "# Meeting\n\n![[assets/standup.m4a]]\n",
        )
        .expect("write note");

        let audio = media_inspect_blocking(&root, "assets/standup.m4a", Some("#t=1:23"))
            .expect("media_inspect audio");
        assert_eq!(audio.kind, "audio");
        assert_eq!(audio.start_seconds, Some(83.0));
        assert_eq!(audio.end_seconds, None);
        assert_eq!(audio.formatted_time, "1:23");
        assert_eq!(audio.markdown_snippet, "![[assets/standup.m4a#t=83]]");

        let video = media_inspect_blocking(&root, "assets/demo.mp4", Some("t=0:30,1:45"))
            .expect("media_inspect video");
        assert_eq!(video.kind, "video");
        assert_eq!(video.start_seconds, Some(30.0));
        assert_eq!(video.end_seconds, Some(105.0));
        assert_eq!(video.formatted_time, "0:30 – 1:45");
        assert_eq!(video.markdown_snippet, "![[assets/demo.mp4#t=30,105]]");

        let saved = media_save_transcript_blocking(
            &root,
            "assets/standup.m4a",
            "pages/Meeting.md",
            "Omówiliśmy wdrożenie wyszukiwania semantycznego.",
            Some(83.0),
        )
        .expect("save transcript");
        assert!(saved.ok);
        assert_eq!(saved.page_id, "pages/Meeting.md");

        let note_after =
            fs::read_to_string(dir.path().join("pages").join("Meeting.md")).expect("read note");
        assert!(note_after.contains("[[assets/standup.m4a#t=83|1:23]]"));
        assert!(note_after.contains("Omówiliśmy wdrożenie wyszukiwania semantycznego."));

        let audio_after = media_inspect_blocking(&root, "assets/standup.m4a", Some("#t=1:23"))
            .expect("media_inspect after transcript");
        assert!(
            audio_after
                .existing_transcript
                .as_deref()
                .is_some_and(|t| t.contains("wyszukiwania semantycznego"))
        );
    }

    #[test]
    fn webpicture_rejects_private_and_loopback_urls() {
        let unsafe_urls = [
            "http://127.0.0.1/x.png",
            "http://169.254.169.254/a.png",
            "file:///etc/passwd",
            "http://localhost/avatar.jpg",
            "http://[::1]/secret.png",
            "http://192.168.1.10/cam.jpg",
            "http://10.0.0.5/internal.png",
            "http://172.16.0.2/private.webp",
            "http://nas.local/photo.jpg",
            "javascript:alert(1)",
        ];
        for bad in unsafe_urls {
            assert!(
                validate_public_webpicture_url(bad).is_err(),
                "must reject unsafe URL: {bad}"
            );
        }

        let public_url = validate_public_webpicture_url("https://example.com/media/diagram.png")
            .expect("public https image url must pass");
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().to_string_lossy().into_owned();
        let saved =
            save_webpicture_to_vault_blocking(&root, &public_url, &minimal_png(), None, None)
                .expect("saving verified PNG bytes must succeed");
        assert!(saved.ok);
        assert_eq!(saved.saved_path, "assets/diagram.png");
        assert_eq!(saved.mime_type, "image/png");
        assert_eq!(saved.markdown_embed, "![[assets/diagram.png]]");

        // Non-image bytes (e.g. HTML error page) must be rejected.
        let html_err = save_webpicture_to_vault_blocking(
            &root,
            &public_url,
            b"<html><body>404 Not Found</body></html>",
            None,
            None,
        );
        assert!(html_err.is_err());
    }

    #[test]
    fn semantic_chunk_index_and_hybrid_fusion_search_on_temp_vault() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().to_string_lossy().into_owned();
        fs::create_dir_all(dir.path().join("pages")).expect("create pages");

        fs::write(
            dir.path().join("pages").join("Sernik.md"),
            "# Przepis na sernik krakowski\n\n\
             Składniki: kilogram twarogu, masło, jajka, cukier puder i rodzynki.\n\
             Pieczenie ciasta w piekarniku nagrzanym do 180 stopni przez godzinę.\n",
        )
        .expect("write sernik");
        fs::write(
            dir.path().join("pages").join("Architektura.md"),
            "# Architektura Rust i Tauri\n\n\
             Natywny rdzeń w języku Rust obsługuje asynchroniczny IPC, kryptografię AES-GCM\n\
             oraz lokalny indeks wektorowy bez zewnętrznego serwera.\n",
        )
        .expect("write architektura");
        fs::write(
            dir.path().join("pages").join("Maraton.md"),
            "# Plan treningowy na maraton\n\n\
             Biegi długie w drugiej strefie tętna, interwały progowe na stadionie,\n\
             regeneracja mięśniowa i rozciąganie po każdym treningu biegowym.\n",
        )
        .expect("write maraton");

        let before = semantic_status_blocking(&root).expect("status before");
        assert!(before.available);
        assert_eq!(before.indexed_notes, 0);

        let reindexed = semantic_reindex_blocking(&root, None).expect("semantic reindex");
        assert!(reindexed.ok);
        assert_eq!(reindexed.indexed_notes, 3);
        assert!(reindexed.indexed_chunks >= 3);

        let after = semantic_status_blocking(&root).expect("status after");
        assert_eq!(after.indexed_notes, 3);
        assert_eq!(after.indexed_chunks, reindexed.indexed_chunks);
        assert_eq!(after.vector_dim, LOCAL_EMBEDDING_DIM);
        assert!(after.last_indexed_at.is_some());

        let baking = semantic_search_blocking(&root, "pieczenie ciasta z twarogiem", Some(5), None)
            .expect("search baking");
        assert!(!baking.hits.is_empty());
        assert_eq!(baking.hits[0].page_id, "pages/Sernik.md");

        let rust_q =
            semantic_search_blocking(&root, "kryptografia Rust indeks wektorowy", Some(5), None)
                .expect("search rust");
        assert!(!rust_q.hits.is_empty());
        assert_eq!(rust_q.hits[0].page_id, "pages/Architektura.md");

        let run_q =
            semantic_search_blocking(&root, "interwały biegi maraton regeneracja", Some(5), None)
                .expect("search marathon");
        assert!(!run_q.hits.is_empty());
        assert_eq!(run_q.hits[0].page_id, "pages/Maraton.md");
    }

    #[test]
    fn semantic_search_skips_mismatched_local_vector_for_external_index() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().to_string_lossy().into_owned();
        fs::create_dir_all(dir.path().join("pages")).expect("create pages");
        fs::write(
            dir.path().join("pages").join("Rust.md"),
            "# Rust Async\n\nTokio tasks and structured concurrency.\n",
        )
        .expect("write note");

        // Index with a non-256-dim external embedding model (e.g. 8-dim mock OpenAI vector).
        let ext_vec = vec![0.5f32, 0.5, 0.5, 0.5, 0.0, 0.0, 0.0, 0.0];
        let reindexed = semantic_reindex_blocking(
            &root,
            Some(("openai:text-embedding-3-small".to_owned(), vec![ext_vec])),
        )
        .expect("external reindex");
        assert!(reindexed.ok);

        // Querying with remote_query_vector = None must NOT pass a 256-dim TF-IDF vector;
        // it cleanly skips semantic scoring and returns lexical matches with semantic_score == 0.
        let res = semantic_search_blocking(&root, "Tokio concurrency", Some(5), None)
            .expect("lexical fallback search");
        assert_eq!(res.hits.len(), 1);
        assert_eq!(res.hits[0].page_id, "pages/Rust.md");
        assert_eq!(res.hits[0].semantic_score, 0.0);
        assert!(res.hits[0].lexical_score > 0.0);
    }

    const BOM: &str = "\u{feff}";

    /// Every line break in `bytes` is "\r\n" (no bare "\n" or "\r").
    fn assert_all_crlf(bytes: &[u8]) {
        for (i, b) in bytes.iter().enumerate() {
            if *b == b'\n' {
                assert!(
                    i > 0 && bytes[i - 1] == b'\r',
                    "bare LF at byte {i} in {:?}",
                    String::from_utf8_lossy(bytes)
                );
            }
            if *b == b'\r' {
                assert_eq!(
                    bytes.get(i + 1),
                    Some(&b'\n'),
                    "bare CR at byte {i} in {:?}",
                    String::from_utf8_lossy(bytes)
                );
            }
        }
    }

    fn vault_with_scan_source() -> (tempfile::TempDir, String) {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().to_string_lossy().into_owned();
        fs::create_dir_all(dir.path().join("assets")).expect("create assets");
        fs::write(dir.path().join("assets/strona.jpg"), minimal_jpeg(800, 600))
            .expect("write jpeg");
        fs::write(dir.path().join("assets/rozmowa.m4a"), b"not really audio")
            .expect("write recording");
        (dir, root)
    }

    fn scan_into(root: &str, name: &str, page: &str) -> Result<DocScanToPdfResultDto, String> {
        docscan_to_pdf_blocking(
            root,
            &["assets/strona.jpg".to_owned()],
            Some(name),
            Some(page),
        )
    }

    fn picture_into(
        root: &str,
        name: &str,
        page: &str,
    ) -> Result<WebPictureDownloadResultDto, String> {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend_from_slice(&minimal_png()[8..]);
        let url = web_url("https://example.com/obrazek.png").expect("url");
        save_webpicture_to_vault_blocking(root, &url, &png, Some(name), Some(page))
    }

    #[test]
    fn embed_insertion_keeps_crlf_bom_and_untouched_bytes() {
        let (dir, root) = vault_with_scan_source();
        let original = format!("{BOM}# Zażółć gęślą jaźń\r\n\r\n- ąćęłńóśźż\r\n- druga linia\r\n");
        let note = dir.path().join("Notatka.md");
        fs::write(&note, &original).expect("write note");

        let scanned = scan_into(&root, "skan", "Notatka.md").expect("docscan into note");
        let after_scan = fs::read(&note).expect("read note");
        assert!(
            after_scan.starts_with(original.as_bytes()),
            "untouched bytes changed"
        );
        assert_eq!(
            &after_scan[original.len()..],
            format!("\r\n{}\r\n", scanned.markdown_embed).as_bytes()
        );
        assert_all_crlf(&after_scan);

        let picture = picture_into(&root, "obrazek", "Notatka.md").expect("picture into note");
        let after_picture = fs::read(&note).expect("read note");
        assert!(
            after_picture.starts_with(&after_scan),
            "untouched bytes changed"
        );
        assert_eq!(
            &after_picture[after_scan.len()..],
            format!("\r\n{}\r\n", picture.markdown_embed).as_bytes()
        );
        assert!(after_picture.starts_with(BOM.as_bytes()));
        assert_all_crlf(&after_picture);
    }

    #[test]
    fn a_picture_for_an_encrypted_day_is_not_saved() {
        let (dir, root) = vault_with_scan_source();
        let day = dir.path().join("journals/2026-12-24.mdenc");
        fs::create_dir_all(day.parent().unwrap()).unwrap();
        fs::write(&day, "{}").unwrap();
        for page in ["journals/2026-12-24.md", "journals/2026-12-24.mdenc"] {
            let refused = picture_into(&root, "żaba", page);
            assert!(refused.unwrap_err().contains("2026-12-24.mdenc"));
        }
        assert_eq!(fs::read_dir(dir.path().join("assets")).unwrap().count(), 2);
    }

    #[test]
    fn embed_insertion_creates_a_missing_note() {
        let (dir, root) = vault_with_scan_source();
        let scanned = scan_into(&root, "nowy skan", "Nowa notatka ąę.md").expect("docscan");
        let created = fs::read_to_string(dir.path().join("Nowa notatka ąę.md")).expect("note");
        assert_eq!(created, format!("{}\n", scanned.markdown_embed));
    }

    #[test]
    fn transcript_insertion_keeps_crlf_bom_and_untouched_bytes() {
        let (dir, root) = vault_with_scan_source();

        // No embed of the recording yet: the embed and the transcript are appended.
        let original = format!("{BOM}# Spotkanie — Zażółć\r\n\r\nNotatki: ąćęłńóśźż\r\n");
        let note = dir.path().join("Spotkanie.md");
        fs::write(&note, &original).expect("write note");
        media_save_transcript_blocking(
            &root,
            "assets/rozmowa.m4a",
            "Spotkanie.md",
            "Zażółć gęślą jaźń",
            None,
        )
        .expect("transcript into note");
        let after = fs::read(&note).expect("read note");
        assert!(
            after.starts_with(original.as_bytes()),
            "untouched bytes changed"
        );
        let tail = String::from_utf8(after[original.len()..].to_vec()).expect("utf-8");
        assert!(tail.contains("![[assets/rozmowa.m4a]]"), "{tail:?}");
        assert!(tail.contains("Zażółć gęślą jaźń"), "{tail:?}");
        assert_all_crlf(&after);

        // The recording is embedded already: the transcript goes under it.
        let original = format!("{BOM}- ![[assets/rozmowa.m4a]]\r\n- ąćęłńóśźż\r\n");
        let note = dir.path().join("Druga.md");
        fs::write(&note, &original).expect("write note");
        media_save_transcript_blocking(
            &root,
            "assets/rozmowa.m4a",
            "Druga.md",
            "Gęślą jaźń",
            Some(3.0),
        )
        .expect("transcript under embed");
        let after = fs::read(&note).expect("read note");
        assert!(after.starts_with(format!("{BOM}- ![[assets/rozmowa.m4a]]\r\n").as_bytes()));
        assert!(after.ends_with("- ąćęłńóśźż\r\n".as_bytes()));
        assert!(String::from_utf8_lossy(&after).contains("Gęślą jaźń"));
        assert_all_crlf(&after);
    }

    #[cfg(unix)]
    struct RestorePermissions(PathBuf);

    #[cfg(unix)]
    impl Drop for RestorePermissions {
        fn drop(&mut self) {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o644));
        }
    }

    /// `path` made unreadable (`chmod 000`) until the guard drops; `None` when the process can
    /// read it anyway (root).
    #[cfg(unix)]
    fn make_unreadable(path: &Path) -> Option<RestorePermissions> {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o000)).expect("chmod 000");
        let guard = RestorePermissions(path.to_path_buf());
        if fs::read(path).is_ok() {
            return None;
        }
        Some(guard)
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_note_is_an_error_and_left_untouched() {
        let (dir, root) = vault_with_scan_source();
        let original = format!("{BOM}# Zażółć gęślą jaźń\r\n- ąćęłńóśźż\r\n");
        for (name, transcript) in [("Obraz.md", false), ("Nagranie.md", true)] {
            let note = dir.path().join(name);
            fs::write(&note, &original).expect("write note");
            let Some(guard) = make_unreadable(&note) else {
                eprintln!("skipped: the process can read a chmod 000 file (root?)");
                return;
            };
            let result = if transcript {
                media_save_transcript_blocking(&root, "assets/rozmowa.m4a", name, "Gęślą", None)
                    .map(|_| ())
            } else {
                scan_into(&root, name.trim_end_matches(".md"), name).map(|_| ())
            };
            drop(guard);
            assert!(
                result.is_err(),
                "{name}: an unreadable note must be an error"
            );
            assert_eq!(
                fs::read(&note).expect("read note"),
                original.as_bytes(),
                "{name}: an unreadable note must not be changed"
            );
        }
    }

    #[test]
    fn concurrent_edit_is_kept_and_the_insertion_retried() {
        let (dir, root) = vault_with_scan_source();
        let original = "# Zażółć\r\n- ąćęłńóśźż\r\n";
        let concurrent = "# Zażółć\r\n- ąćęłńóśźż\r\n- dopisane w tej chwili\r\n";
        for (name, transcript) in [("Obraz.md", false), ("Nagranie.md", true)] {
            let note = dir.path().join(name);
            fs::write(&note, original).expect("write note");
            let mut fired = false;
            let guard = NoteWriteHookGuard::install(move |abs| {
                if !fired {
                    fired = true;
                    fs::write(abs, concurrent).expect("concurrent write");
                }
            });
            let result = if transcript {
                media_save_transcript_blocking(&root, "assets/rozmowa.m4a", name, "Gęślą", None)
                    .map(|_| ())
            } else {
                scan_into(&root, name.trim_end_matches(".md"), name).map(|_| ())
            };
            drop(guard);
            result.expect("insertion after a concurrent edit");
            let after = fs::read_to_string(&note).expect("read note");
            assert!(
                after.starts_with(concurrent),
                "{name}: concurrent edit lost: {after:?}"
            );
            assert!(after.len() > concurrent.len(), "{name}: nothing inserted");
            assert_all_crlf(after.as_bytes());
        }
    }

    #[test]
    fn note_that_keeps_changing_is_an_error_not_clobbered() {
        let (dir, root) = vault_with_scan_source();
        for (name, transcript) in [("Obraz.md", false), ("Nagranie.md", true)] {
            let note = dir.path().join(name);
            fs::write(&note, "# Zażółć\r\n").expect("write note");
            let mut round = 0;
            let guard = NoteWriteHookGuard::install(move |abs| {
                round += 1;
                fs::write(abs, format!("# Zażółć\r\n- edycja {round} ąę\r\n"))
                    .expect("concurrent write");
            });
            let result = if transcript {
                media_save_transcript_blocking(&root, "assets/rozmowa.m4a", name, "Gęślą", None)
                    .map(|_| ())
            } else {
                scan_into(&root, name.trim_end_matches(".md"), name).map(|_| ())
            };
            drop(guard);
            let err = result.expect_err("a note that never settles must be an error");
            assert!(err.contains("changed"), "{name}: {err}");
            let after = fs::read_to_string(&note).expect("read note");
            assert!(
                after.starts_with("# Zażółć\r\n- edycja "),
                "{name}: clobbered: {after:?}"
            );
            assert!(!after.contains("![["), "{name}: {after:?}");
        }
    }
}
