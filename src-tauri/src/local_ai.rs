//! On-device local LLM (`llama.cpp` / GGUF), shared resumable SHA-256 model downloader
//! (LLM GGUF, Semantic E5 GGUF, and Whisper `.bin`), custom GGUF + multimodal projector
//! (`mmproj`) inspection via [`brulion_ai::gguf`] & [`brulion_ai::ownmodels`], and managed local
//! `llama-server` lifecycle for chat, vision, and neural embeddings.

#![forbid(unsafe_code)]

use std::collections::{HashMap, HashSet};
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use brulion_ai::cpus::{compute_cores, cpu_cores_here};
use brulion_ai::gguf::read_gguf_file;
use brulion_ai::local::{LocalFile, LocalModel, local_model, local_models};
use brulion_ai::ownmodels::{
    OWN_MODELS_FILE, OwnModel, is_projector, local_model_of, own_model_from, read_own_models,
    write_own_models,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_http::reqwest;

use crate::backend::AppBackend;

/// Event emitted to the webview as model downloads progress, verify, pause, finish, or fail.
pub const LOCAL_MODEL_PROGRESS_EVENT: &str = "brulion://local-model-progress";

/// Maximum chunk size read during SHA-256 verification (4 MiB).
const HASH_BUF_BYTES: usize = 4 * 1024 * 1024;

/// Maximum time to wait for `llama-server /health` after spawn.
const LLAMA_STARTUP_TIMEOUT: Duration = Duration::from_secs(30);

/// Default context window tokens for local LLM sessions.
pub const DEFAULT_LOCAL_CONTEXT_TOKENS: u32 = 16_384;

/// Monotonic sequence counter for session token & temp file generation.
static LOCAL_AI_SEQ: AtomicU64 = AtomicU64::new(1);

// ---------------------------------------------------------------------------
// Shared model storage helpers
// ---------------------------------------------------------------------------

/// Model category stored under `<app_data_dir>/models/<kind>/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModelKind {
    Llm,
    Semantic,
    Speech,
}

impl ModelKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Llm => "llm",
            Self::Semantic => "semantic",
            Self::Speech => "speech",
        }
    }

    pub const fn subdir(self) -> &'static str {
        match self {
            Self::Llm => "llm",
            Self::Semantic => "semantic",
            Self::Speech => "speech",
        }
    }
}

/// Resolves `<app_data_dir>/models/<kind>/`, creating it if necessary.
pub fn models_dir_for<R: Runtime>(app: &AppHandle<R>, kind: ModelKind) -> Result<PathBuf, String> {
    let base = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Cannot resolve app data directory: {e}"))?;
    let dir = base.join("models").join(kind.subdir());
    fs::create_dir_all(&dir)
        .map_err(|e| format!("Cannot create models directory {}: {e}", dir.display()))?;
    Ok(dir)
}

/// Resolves `<app_data_dir>/bin/` where optional bundled/downloaded runtime binaries may live.
pub fn app_bin_dir<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("bin"))
}

fn downloaded_marker(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.downloaded"))
}

fn part_file(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.part"))
}

/// Checks whether a curated model's files are all completely downloaded on disk (with its
/// completion marker present, non-empty verified files, and no lingering `.part` files).
pub fn is_model_installed(dir: &Path, model: &LocalModel) -> bool {
    if model.own {
        let p = Path::new(&model.file.path);
        return p.is_file()
            && (model.projector.path.is_empty() || Path::new(&model.projector.path).is_file());
    }
    let files = model.files();
    if files.is_empty() || !downloaded_marker(dir, &model.id).is_file() {
        return false;
    }
    files.iter().all(|f| {
        if part_file(dir, &f.name).exists() {
            return false;
        }
        let p = dir.join(&f.name);
        fs::metadata(&p)
            .map(|m| m.is_file() && m.len() > 0 && (f.bytes <= 0 || m.len() as i64 == f.bytes))
            .unwrap_or(false)
    })
}

/// Counts bytes already downloaded (complete files + `.part` files) for a model.
pub fn model_received_bytes(dir: &Path, model: &LocalModel) -> u64 {
    if model.own {
        return model.bytes().max(0) as u64;
    }
    let mut sum = 0u64;
    for f in model.files() {
        let final_path = dir.join(&f.name);
        if let Ok(meta) = fs::metadata(&final_path)
            && meta.is_file()
        {
            sum = sum.saturating_add(meta.len());
            continue;
        }
        let part = part_file(dir, &f.name);
        if let Ok(meta) = fs::metadata(&part)
            && meta.is_file()
        {
            sum = sum.saturating_add(meta.len());
        }
    }
    sum
}

/// Deletes a curated model's files from `dir` without deleting files still needed by `keep_models`.
pub fn delete_curated_model_files(
    dir: &Path,
    model: &LocalModel,
    all_catalog: &[LocalModel],
) -> Result<(), String> {
    let _ = fs::remove_file(downloaded_marker(dir, &model.id));
    let mut shared: HashSet<String> = HashSet::new();
    for other in all_catalog {
        if other.id == model.id {
            continue;
        }
        if is_model_installed(dir, other) {
            for f in other.files() {
                shared.insert(f.name);
            }
        }
    }
    for f in model.files() {
        let _ = fs::remove_file(part_file(dir, &f.name));
        if !shared.contains(&f.name) {
            let target = dir.join(&f.name);
            if target.exists() {
                fs::remove_file(&target)
                    .map_err(|e| format!("Cannot remove model file {}: {e}", target.display()))?;
            }
        }
    }
    Ok(())
}

/// Computes lowercase hex SHA-256 of `path`, checking `cancel` periodically.
pub fn sha256_file_hex(path: &Path, cancel: Option<&AtomicBool>) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| {
        format!(
            "Cannot open {} for SHA-256 verification: {e}",
            path.display()
        )
    })?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; HASH_BUF_BYTES];
    loop {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            return Err("paused".to_owned());
        }
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("Read error while verifying {}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

// ---------------------------------------------------------------------------
// Progress & Download Manager (shared by LLM, Semantic E5, and Whisper)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalModelProgressDto {
    pub kind: ModelKind,
    pub model_id: String,
    /// `"idle" | "downloading" | "verifying" | "paused" | "ready" | "error"`
    pub status: String,
    pub received_bytes: u64,
    pub total_bytes: u64,
    pub percent: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
struct ActiveDownload {
    generation: u64,
    cancel: Arc<AtomicBool>,
    progress: LocalModelProgressDto,
}

#[derive(Default)]
pub struct ModelDownloadManager {
    next_generation: AtomicU64,
    jobs: Mutex<HashMap<(ModelKind, String), ActiveDownload>>,
}

impl ModelDownloadManager {
    fn next_gen(&self) -> u64 {
        self.next_generation
            .fetch_add(1, Ordering::Relaxed)
            .saturating_add(1)
    }

    pub fn snapshot(&self, kind: ModelKind, model_id: &str) -> Option<LocalModelProgressDto> {
        let guard = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .get(&(kind, model_id.to_owned()))
            .map(|j| j.progress.clone())
    }

    pub fn is_active(&self, kind: ModelKind, model_id: &str) -> bool {
        let guard = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .get(&(kind, model_id.to_owned()))
            .is_some_and(|j| j.progress.status == "downloading" || j.progress.status == "verifying")
    }

    pub fn is_current_generation(&self, kind: ModelKind, model_id: &str, generation: u64) -> bool {
        let guard = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .get(&(kind, model_id.to_owned()))
            .is_some_and(|j| j.generation == generation)
    }

    pub fn pause(&self, kind: ModelKind, model_id: &str) -> bool {
        let mut guard = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(job) = guard.get_mut(&(kind, model_id.to_owned())) {
            job.cancel.store(true, Ordering::Release);
            job.progress.status = "paused".to_owned();
            true
        } else {
            false
        }
    }

    /// Cancels and detaches any tracked download job so a stale paused/in-flight task cannot
    /// overwrite status or touch `.part` files after the model is deleted.
    pub fn cancel_and_remove(&self, kind: ModelKind, model_id: &str) -> bool {
        let mut guard = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(job) = guard.remove(&(kind, model_id.to_owned())) {
            job.cancel.store(true, Ordering::Release);
            true
        } else {
            false
        }
    }

    fn update_progress_if_current(&self, generation: u64, dto: &LocalModelProgressDto) -> bool {
        let mut guard = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(job) = guard.get_mut(&(dto.kind, dto.model_id.clone()))
            && job.generation == generation
        {
            job.progress = dto.clone();
            return true;
        }
        false
    }

    fn set_progress<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        generation: u64,
        dto: LocalModelProgressDto,
    ) -> bool {
        if self.update_progress_if_current(generation, &dto) {
            let _ = app.emit(LOCAL_MODEL_PROGRESS_EVENT, &dto);
            true
        } else {
            false
        }
    }

    fn clear_job(&self, kind: ModelKind, model_id: &str, generation: u64) {
        let mut guard = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        let key = (kind, model_id.to_owned());
        if guard.get(&key).is_some_and(|j| j.generation == generation) {
            guard.remove(&key);
        }
    }

    /// Registers a new download generation when no active download/verification is already running.
    fn begin_job(
        &self,
        initial: LocalModelProgressDto,
    ) -> Result<(u64, Arc<AtomicBool>), LocalModelProgressDto> {
        let key = (initial.kind, initial.model_id.clone());
        let mut guard = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = guard.get(&key)
            && (existing.progress.status == "downloading"
                || existing.progress.status == "verifying")
        {
            return Err(existing.progress.clone());
        }
        let generation = self.next_gen();
        let cancel = Arc::new(AtomicBool::new(false));
        guard.insert(
            key,
            ActiveDownload {
                generation,
                cancel: Arc::clone(&cancel),
                progress: initial,
            },
        );
        Ok((generation, cancel))
    }

    /// Starts (or resumes) an async HTTP Range download for `model` into `dir`.
    pub fn start_download<R: Runtime>(
        self: &Arc<Self>,
        app: AppHandle<R>,
        kind: ModelKind,
        dir: PathBuf,
        model: LocalModel,
    ) -> Result<LocalModelProgressDto, String> {
        if model.own {
            return Err("Custom local models do not need downloading".to_owned());
        }
        if is_model_installed(&dir, &model) {
            let total = model.bytes().max(0) as u64;
            return Ok(LocalModelProgressDto {
                kind,
                model_id: model.id,
                status: "ready".to_owned(),
                received_bytes: total,
                total_bytes: total,
                percent: 100,
                file_name: None,
                error: None,
            });
        }

        let total_bytes = model.bytes().max(0) as u64;
        let initial_received = model_received_bytes(&dir, &model);
        let initial_pct = compute_percent(initial_received, total_bytes);
        let initial = LocalModelProgressDto {
            kind,
            model_id: model.id.clone(),
            status: "downloading".to_owned(),
            received_bytes: initial_received,
            total_bytes,
            percent: initial_pct,
            file_name: model.files().first().map(|f| f.name.clone()),
            error: None,
        };

        let (generation, cancel) = match self.begin_job(initial.clone()) {
            Ok(pair) => pair,
            Err(existing) => return Ok(existing),
        };

        let _ = app.emit(LOCAL_MODEL_PROGRESS_EVENT, &initial);
        let manager = Arc::clone(self);
        tauri::async_runtime::spawn(async move {
            let outcome = download_model_files(
                &manager,
                &app,
                kind,
                &dir,
                &model,
                generation,
                &cancel,
                total_bytes,
            )
            .await;
            if !manager.is_current_generation(kind, &model.id, generation) {
                return;
            }
            match outcome {
                Ok(()) => {
                    let done = LocalModelProgressDto {
                        kind,
                        model_id: model.id.clone(),
                        status: "ready".to_owned(),
                        received_bytes: total_bytes,
                        total_bytes,
                        percent: 100,
                        file_name: None,
                        error: None,
                    };
                    manager.set_progress(&app, generation, done);
                    manager.clear_job(kind, &model.id, generation);
                }
                Err(err) if err == "paused" || err == "superseded" => {
                    let received = model_received_bytes(&dir, &model);
                    let paused = LocalModelProgressDto {
                        kind,
                        model_id: model.id.clone(),
                        status: "paused".to_owned(),
                        received_bytes: received,
                        total_bytes,
                        percent: compute_percent(received, total_bytes),
                        file_name: None,
                        error: None,
                    };
                    manager.set_progress(&app, generation, paused);
                }
                Err(err) => {
                    let received = model_received_bytes(&dir, &model);
                    let failed = LocalModelProgressDto {
                        kind,
                        model_id: model.id.clone(),
                        status: "error".to_owned(),
                        received_bytes: received,
                        total_bytes,
                        percent: compute_percent(received, total_bytes),
                        file_name: None,
                        error: Some(err),
                    };
                    manager.set_progress(&app, generation, failed);
                }
            }
        });

        Ok(initial)
    }
}

fn compute_percent(received: u64, total: u64) -> u8 {
    if total == 0 {
        return 0;
    }
    ((received.saturating_mul(100)) / total).min(100) as u8
}

#[allow(clippy::too_many_arguments)]
async fn download_model_files<R: Runtime>(
    manager: &ModelDownloadManager,
    app: &AppHandle<R>,
    kind: ModelKind,
    dir: &Path,
    model: &LocalModel,
    generation: u64,
    cancel: &Arc<AtomicBool>,
    total_bytes: u64,
) -> Result<(), String> {
    fs::create_dir_all(dir)
        .map_err(|e| format!("Cannot create model folder {}: {e}", dir.display()))?;

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| format!("Cannot initialize HTTP client: {e}"))?;

    for file in model.files() {
        if cancel.load(Ordering::Acquire)
            || !manager.is_current_generation(kind, &model.id, generation)
        {
            return Err("paused".to_owned());
        }
        download_single_file(
            &client,
            manager,
            app,
            kind,
            dir,
            model,
            &file,
            generation,
            cancel,
            total_bytes,
        )
        .await?;
    }

    if cancel.load(Ordering::Acquire) || !manager.is_current_generation(kind, &model.id, generation)
    {
        return Err("superseded".to_owned());
    }
    fs::write(downloaded_marker(dir, &model.id), b"ok\n")
        .map_err(|e| format!("Cannot write download marker for {}: {e}", model.id))?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn download_single_file<R: Runtime>(
    client: &reqwest::Client,
    manager: &ModelDownloadManager,
    app: &AppHandle<R>,
    kind: ModelKind,
    dir: &Path,
    model: &LocalModel,
    file: &LocalFile,
    generation: u64,
    cancel: &Arc<AtomicBool>,
    total_bytes: u64,
) -> Result<(), String> {
    let check_active = || -> Result<(), String> {
        if !manager.is_current_generation(kind, &model.id, generation) {
            return Err("superseded".to_owned());
        }
        if cancel.load(Ordering::Acquire) {
            return Err("paused".to_owned());
        }
        Ok(())
    };
    check_active()?;

    let final_path = dir.join(&file.name);
    if !part_file(dir, &file.name).exists()
        && fs::metadata(&final_path)
            .map(|m| {
                m.is_file() && m.len() > 0 && (file.bytes <= 0 || m.len() as i64 == file.bytes)
            })
            .unwrap_or(false)
    {
        return Ok(());
    }

    let part_path = part_file(dir, &file.name);
    let mut existing_len = fs::metadata(&part_path)
        .map(|m| if m.is_file() { m.len() } else { 0 })
        .unwrap_or(0);

    if file.bytes > 0 && existing_len > file.bytes as u64 {
        check_active()?;
        let _ = fs::remove_file(&part_path);
        existing_len = 0;
    }

    if file.bytes <= 0 || existing_len < file.bytes as u64 {
        let mut req = client
            .get(&file.url)
            .header("Accept-Encoding", "identity")
            .header("User-Agent", "Brulion/0.43");
        if existing_len > 0 {
            req = req.header("Range", format!("bytes={existing_len}-"));
        }
        let mut resp = req
            .send()
            .await
            .map_err(|e| format!("Download failed for {}: {e}", file.name))?;
        check_active()?;

        let status = resp.status();
        let append = status == reqwest::StatusCode::PARTIAL_CONTENT && existing_len > 0;
        if !status.is_success() {
            return Err(format!(
                "Server returned HTTP {} for {}",
                status.as_u16(),
                file.name
            ));
        }

        let mut out = if append {
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(&part_path)
                .map_err(|e| format!("Cannot reopen {}: {e}", part_path.display()))?
        } else {
            File::create(&part_path)
                .map_err(|e| format!("Cannot create {}: {e}", part_path.display()))?
        };

        let mut last_emit = Instant::now();
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| format!("Network error downloading {}: {e}", file.name))?
        {
            if let Err(stop) = check_active() {
                let _ = out.flush();
                return Err(stop);
            }
            out.write_all(&chunk)
                .map_err(|e| format!("Disk write failed for {}: {e}", file.name))?;
            if last_emit.elapsed() >= Duration::from_millis(120) {
                last_emit = Instant::now();
                let received = model_received_bytes(dir, model);
                manager.set_progress(
                    app,
                    generation,
                    LocalModelProgressDto {
                        kind,
                        model_id: model.id.clone(),
                        status: "downloading".to_owned(),
                        received_bytes: received,
                        total_bytes,
                        percent: compute_percent(received, total_bytes),
                        file_name: Some(file.name.clone()),
                        error: None,
                    },
                );
            }
        }
        out.flush()
            .map_err(|e| format!("Disk flush failed for {}: {e}", file.name))?;
    }

    check_active()?;
    if !file.sha256.is_empty() {
        let received = model_received_bytes(dir, model);
        manager.set_progress(
            app,
            generation,
            LocalModelProgressDto {
                kind,
                model_id: model.id.clone(),
                status: "verifying".to_owned(),
                received_bytes: received,
                total_bytes,
                percent: compute_percent(received, total_bytes),
                file_name: Some(file.name.clone()),
                error: None,
            },
        );
        let verify_path = part_path.clone();
        let verify_cancel = Arc::clone(cancel);
        let actual = tauri::async_runtime::spawn_blocking(move || {
            sha256_file_hex(&verify_path, Some(verify_cancel.as_ref()))
        })
        .await
        .map_err(|e| format!("Verification task failed: {e}"))??;

        check_active()?;
        if !actual.eq_ignore_ascii_case(&file.sha256) {
            let _ = fs::remove_file(&part_path);
            return Err(format!(
                "SHA-256 mismatch for {}: expected {}, got {}",
                file.name, file.sha256, actual
            ));
        }
    }

    check_active()?;
    fs::rename(&part_path, &final_path).map_err(|e| {
        format!(
            "Cannot move verified file {} into place: {e}",
            final_path.display()
        )
    })?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Custom GGUF Models (`own-models.json`)
// ---------------------------------------------------------------------------

pub fn load_own_models_in(dir: &Path) -> Vec<OwnModel> {
    let path = dir.join(OWN_MODELS_FILE);
    match fs::read(&path) {
        Ok(bytes) => read_own_models(&bytes),
        Err(_) => Vec::new(),
    }
}

pub fn save_own_models_in(dir: &Path, models: &[OwnModel]) -> Result<(), String> {
    fs::create_dir_all(dir)
        .map_err(|e| format!("Cannot create models directory {}: {e}", dir.display()))?;
    let path = dir.join(OWN_MODELS_FILE);
    let tmp = dir.join(format!(
        ".own-models.tmp-{}",
        LOCAL_AI_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let bytes = write_own_models(models);
    fs::write(&tmp, bytes).map_err(|e| format!("Cannot write temporary {}: {e}", tmp.display()))?;
    fs::rename(&tmp, &path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Cannot save {}: {e}", path.display())
    })
}

/// Inspects a user-picked `.gguf` file and optional multimodal projector `.gguf`, validates via
/// [`brulion_ai::gguf::read_gguf_file`] and [`brulion_ai::ownmodels`], and persists it in
/// `own-models.json`.
pub fn inspect_and_add_custom_gguf(
    dir: &Path,
    model_path: &str,
    custom_name: Option<&str>,
    projector_path: Option<&str>,
) -> Result<OwnModel, String> {
    let trimmed_path = model_path.trim();
    if trimmed_path.is_empty() {
        return Err("Model GGUF path cannot be empty".to_owned());
    }
    let path = Path::new(trimmed_path);
    if !path.is_file() {
        return Err(format!("Model file does not exist: {trimmed_path}"));
    }
    let info = read_gguf_file(path);
    let mut own = own_model_from(trimmed_path, &info, custom_name.unwrap_or("").trim())?;

    if let Some(proj) = projector_path.map(str::trim).filter(|s| !s.is_empty()) {
        let proj_path = Path::new(proj);
        if !proj_path.is_file() {
            return Err(format!("Vision projector file does not exist: {proj}"));
        }
        let proj_info = read_gguf_file(proj_path);
        is_projector(&proj_info)?;
        own.projector = proj.to_owned();
        own.projector_bytes = proj_info.file_bytes;
    }

    let mut list = load_own_models_in(dir);
    if let Some(existing) = list.iter_mut().find(|m| m.id == own.id) {
        *existing = own.clone();
    } else {
        list.push(own.clone());
    }
    save_own_models_in(dir, &list)?;
    Ok(own)
}

/// Attaches or clears a multimodal vision projector (`mmproj-*.gguf`) for an existing custom model.
pub fn set_custom_model_projector(
    dir: &Path,
    model_id: &str,
    projector_path: Option<&str>,
) -> Result<OwnModel, String> {
    let mut list = load_own_models_in(dir);
    let Some(entry) = list.iter_mut().find(|m| m.id == model_id) else {
        return Err(format!("Custom model not found: {model_id}"));
    };
    match projector_path.map(str::trim).filter(|s| !s.is_empty()) {
        Some(proj) => {
            let p = Path::new(proj);
            if !p.is_file() {
                return Err(format!("Vision projector file does not exist: {proj}"));
            }
            let proj_info = read_gguf_file(p);
            is_projector(&proj_info)?;
            entry.projector = proj.to_owned();
            entry.projector_bytes = proj_info.file_bytes;
        }
        None => {
            entry.projector.clear();
            entry.projector_bytes = 0;
        }
    }
    let updated = entry.clone();
    save_own_models_in(dir, &list)?;
    Ok(updated)
}

/// Removes a custom GGUF entry from `own-models.json` (deleting copied files only if `copied`).
pub fn remove_custom_gguf(dir: &Path, model_id: &str) -> Result<bool, String> {
    let mut list = load_own_models_in(dir);
    let before = list.len();
    let removed: Vec<OwnModel> = list.iter().filter(|m| m.id == model_id).cloned().collect();
    list.retain(|m| m.id != model_id);
    if list.len() == before {
        return Ok(false);
    }
    for entry in removed {
        if entry.copied {
            let _ = fs::remove_file(&entry.path);
            if !entry.projector.is_empty() {
                let _ = fs::remove_file(&entry.projector);
            }
        }
    }
    save_own_models_in(dir, &list)?;
    Ok(true)
}

/// Resolves a curated or custom local model by id (falling back to the default curated model).
pub fn resolve_local_model(dir: &Path, model_id: &str) -> Option<LocalModel> {
    let trimmed = model_id.trim();
    if trimmed.is_empty() {
        return local_models().first().cloned();
    }
    if let Some(m) = local_model(trimmed) {
        return Some(m.clone());
    }
    load_own_models_in(dir)
        .into_iter()
        .find(|m| m.id == trimmed)
        .map(|own| local_model_of(&own))
}

/// Computes the concrete filesystem paths `(model_gguf, adapter_gguf, projector_gguf)` for a model.
pub fn resolve_local_model_paths(
    dir: &Path,
    model: &LocalModel,
    override_projector: &str,
) -> (PathBuf, Option<PathBuf>, Option<PathBuf>) {
    let main_path = if !model.file.path.is_empty() {
        PathBuf::from(&model.file.path)
    } else {
        dir.join(&model.file.name)
    };
    let adapter_path = if !model.adapter.name.is_empty() {
        let p = if !model.adapter.path.is_empty() {
            PathBuf::from(&model.adapter.path)
        } else {
            dir.join(&model.adapter.name)
        };
        p.is_file().then_some(p)
    } else {
        None
    };
    let projector_path = if !override_projector.trim().is_empty() {
        let p = PathBuf::from(override_projector.trim());
        p.is_file().then_some(p)
    } else if !model.projector.path.is_empty() {
        let p = PathBuf::from(&model.projector.path);
        p.is_file().then_some(p)
    } else if !model.projector.name.is_empty() {
        let p = dir.join(&model.projector.name);
        p.is_file().then_some(p)
    } else {
        None
    };
    (main_path, adapter_path, projector_path)
}

// ---------------------------------------------------------------------------
// Managed on-device `llama.cpp` server runtime (Chat + Vision + Embeddings)
// ---------------------------------------------------------------------------

/// Discovers a `llama.cpp` binary (`llama-server`, `llama-embedding`, or `llama-cli`) in an
/// explicit user path, next to the Brulion executable, in `<app_data_dir>/bin`, or on `$PATH`.
pub fn find_llama_binary(
    explicit_path: Option<&str>,
    app_bin: Option<&Path>,
    names: &[&str],
) -> Option<PathBuf> {
    if let Some(custom) = explicit_path.map(str::trim).filter(|s| !s.is_empty()) {
        let p = PathBuf::from(custom);
        if p.is_file() {
            return Some(p);
        }
    }

    let mut search_dirs: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = env::current_exe()
        && let Some(parent) = exe.parent()
    {
        search_dirs.push(parent.to_path_buf());
        search_dirs.push(parent.join("bin"));
    }
    if let Some(bin) = app_bin {
        search_dirs.push(bin.to_path_buf());
    }
    if let Some(path_var) = env::var_os("PATH") {
        search_dirs.extend(env::split_paths(&path_var));
    }

    #[cfg(windows)]
    let suffixes = [".exe", ".cmd", ""];
    #[cfg(not(windows))]
    let suffixes = [""];

    for dir in search_dirs {
        for base in names {
            for ext in suffixes {
                let candidate = dir.join(format!("{base}{ext}"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

/// Computes optimal CPU thread count using [`brulion_ai::cpus::compute_cores`].
pub fn effective_compute_threads(override_threads: u32) -> u32 {
    if override_threads > 0 {
        return override_threads.clamp(1, 64);
    }
    let fast = compute_cores(&cpu_cores_here());
    if !fast.is_empty() {
        return (fast.len() as u32).clamp(1, 16);
    }
    let avail = std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(4);
    (avail / 2).clamp(1, 8)
}

fn pick_free_loopback_port() -> Result<u16, String> {
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .map_err(|e| format!("Cannot bind ephemeral loopback port: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("Cannot inspect bound port: {e}"))?
        .port();
    Ok(port)
}

fn random_session_token() -> String {
    let mut hasher = Sha256::new();
    let seq = LOCAL_AI_SEQ.fetch_add(1, Ordering::Relaxed);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    hasher.update(seq.to_le_bytes());
    hasher.update(now.to_le_bytes());
    hasher.update(std::process::id().to_le_bytes());
    let digest = hasher.finalize();
    digest[..16].iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ServerSpec {
    model_path: PathBuf,
    projector_path: Option<PathBuf>,
    context_tokens: u32,
}

#[derive(Clone)]
enum ReadinessState {
    Starting,
    Ready(LlamaEndpoint),
    Failed(String),
}

struct ReadinessGate {
    inner: Mutex<(ReadinessState, Vec<std::task::Waker>)>,
}

impl ReadinessGate {
    fn new() -> Self {
        Self {
            inner: Mutex::new((ReadinessState::Starting, Vec::new())),
        }
    }

    fn mark_ready(&self, endpoint: LlamaEndpoint) {
        let wakers = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !matches!(guard.0, ReadinessState::Starting) {
                return;
            }
            guard.0 = ReadinessState::Ready(endpoint);
            std::mem::take(&mut guard.1)
        };
        for waker in wakers {
            waker.wake();
        }
    }

    fn fail(&self, err: impl Into<String>) {
        let wakers = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !matches!(guard.0, ReadinessState::Starting) {
                return;
            }
            guard.0 = ReadinessState::Failed(err.into());
            std::mem::take(&mut guard.1)
        };
        for waker in wakers {
            waker.wake();
        }
    }

    fn is_starting(&self) -> bool {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        matches!(guard.0, ReadinessState::Starting)
    }

    async fn wait(&self) -> Result<LlamaEndpoint, String> {
        std::future::poll_fn(|cx| {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            match &guard.0 {
                ReadinessState::Ready(endpoint) => std::task::Poll::Ready(Ok(endpoint.clone())),
                ReadinessState::Failed(err) => std::task::Poll::Ready(Err(err.clone())),
                ReadinessState::Starting => {
                    if !guard.1.iter().any(|w| w.will_wake(cx.waker())) {
                        guard.1.push(cx.waker().clone());
                    }
                    std::task::Poll::Pending
                }
            }
        })
        .await
    }
}

struct ManagedServer {
    child: Child,
    model_id: String,
    spec: ServerSpec,
    gate: Arc<ReadinessGate>,
}

impl ManagedServer {
    fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for ManagedServer {
    fn drop(&mut self) {
        self.stop();
    }
}

enum SlotEntry {
    Spawning {
        spec: ServerSpec,
        gate: Arc<ReadinessGate>,
    },
    Active(ManagedServer),
}

impl SlotEntry {
    fn matches_gate(&self, gate: &Arc<ReadinessGate>) -> bool {
        match self {
            Self::Spawning { gate: g, .. } => Arc::ptr_eq(g, gate),
            Self::Active(srv) => Arc::ptr_eq(&srv.gate, gate),
        }
    }

    fn stop_and_fail(self, reason: &str) {
        match self {
            Self::Spawning { gate, .. } => {
                gate.fail(reason);
            }
            Self::Active(mut srv) => {
                srv.stop();
                srv.gate.fail(reason);
            }
        }
    }
}

enum AcquireSlotAction {
    Wait(Arc<ReadinessGate>),
    WaitThenRetry(Arc<ReadinessGate>),
    Spawn(Arc<ReadinessGate>),
}

struct StartupSlotGuard<'a> {
    slot: &'a Mutex<Option<SlotEntry>>,
    gate: Arc<ReadinessGate>,
    completed: bool,
}

impl Drop for StartupSlotGuard<'_> {
    fn drop(&mut self) {
        if self.completed {
            return;
        }
        let taken = {
            let mut guard = self.slot.lock().unwrap_or_else(|e| e.into_inner());
            if guard.as_ref().is_some_and(|e| e.matches_gate(&self.gate)) {
                guard.take()
            } else {
                None
            }
        };
        if let Some(entry) = taken {
            entry.stop_and_fail("llama-server startup cancelled");
        } else {
            self.gate.fail("llama-server startup cancelled");
        }
    }
}

fn stop_slot(slot: &Mutex<Option<SlotEntry>>, reason: &str) {
    let taken = {
        let mut guard = slot.lock().unwrap_or_else(|e| e.into_inner());
        guard.take()
    };
    if let Some(entry) = taken {
        entry.stop_and_fail(reason);
    }
}

/// Active connection handle to a running on-device `llama-server` instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LlamaEndpoint {
    pub base_url: String,
    pub api_key: String,
    pub model_id: String,
    pub supports_vision: bool,
}

/// Shared Tauri managed state for on-device `llama.cpp` chat & embedding servers plus downloads.
pub struct LocalLlamaRuntime {
    pub downloads: Arc<ModelDownloadManager>,
    chat_server: Mutex<Option<SlotEntry>>,
    embed_server: Mutex<Option<SlotEntry>>,
}

impl Default for LocalLlamaRuntime {
    fn default() -> Self {
        Self {
            downloads: Arc::new(ModelDownloadManager::default()),
            chat_server: Mutex::new(None),
            embed_server: Mutex::new(None),
        }
    }
}

impl LocalLlamaRuntime {
    pub fn running_chat_model_id(&self) -> Option<String> {
        let mut guard = self.chat_server.lock().unwrap_or_else(|e| e.into_inner());
        match guard.as_mut() {
            Some(SlotEntry::Active(srv)) => {
                if srv.is_alive() {
                    return Some(srv.model_id.clone());
                }
                if let Some(entry) = guard.take() {
                    drop(guard);
                    entry.stop_and_fail("llama-server exited");
                }
                None
            }
            Some(SlotEntry::Spawning { .. }) | None => None,
        }
    }

    pub fn stop_all(&self) {
        stop_slot(
            &self.chat_server,
            "llama-server stopped before becoming ready",
        );
        stop_slot(
            &self.embed_server,
            "llama-server stopped before becoming ready",
        );
    }

    /// Ensures a single `llama-server` instance for `spec` is running and ready (`/health` 200),
    /// coalescing concurrent callers behind the same [`ReadinessGate`].
    async fn ensure_server_in_slot<F>(
        slot: &Mutex<Option<SlotEntry>>,
        model_id: &str,
        spec: ServerSpec,
        supports_vision: bool,
        build_command: F,
    ) -> Result<LlamaEndpoint, String>
    where
        F: Fn(u16, &str) -> Result<Command, String>,
    {
        let gate = loop {
            let (action, old_entry) = {
                let mut guard = slot.lock().unwrap_or_else(|e| e.into_inner());
                match guard.as_mut() {
                    Some(SlotEntry::Active(srv)) => {
                        if srv.is_alive() && srv.spec == spec {
                            (AcquireSlotAction::Wait(Arc::clone(&srv.gate)), None)
                        } else {
                            let old = guard.take();
                            let new_gate = Arc::new(ReadinessGate::new());
                            *guard = Some(SlotEntry::Spawning {
                                spec: spec.clone(),
                                gate: Arc::clone(&new_gate),
                            });
                            (AcquireSlotAction::Spawn(new_gate), old)
                        }
                    }
                    Some(SlotEntry::Spawning {
                        spec: active_spec,
                        gate,
                    }) => {
                        if *active_spec == spec {
                            (AcquireSlotAction::Wait(Arc::clone(gate)), None)
                        } else {
                            (AcquireSlotAction::WaitThenRetry(Arc::clone(gate)), None)
                        }
                    }
                    None => {
                        let new_gate = Arc::new(ReadinessGate::new());
                        *guard = Some(SlotEntry::Spawning {
                            spec: spec.clone(),
                            gate: Arc::clone(&new_gate),
                        });
                        (AcquireSlotAction::Spawn(new_gate), None)
                    }
                }
            };

            if let Some(old) = old_entry {
                old.stop_and_fail("llama-server restarted");
            }

            match action {
                AcquireSlotAction::Wait(gate) => return gate.wait().await,
                AcquireSlotAction::WaitThenRetry(gate) => {
                    let _ = gate.wait().await;
                }
                AcquireSlotAction::Spawn(gate) => break gate,
            }
        };

        let mut cleanup = StartupSlotGuard {
            slot,
            gate: Arc::clone(&gate),
            completed: false,
        };

        let fail_startup = |cleanup: &mut StartupSlotGuard<'_>, err: String| -> String {
            let taken = {
                let mut guard = slot.lock().unwrap_or_else(|e| e.into_inner());
                if guard.as_ref().is_some_and(|e| e.matches_gate(&gate)) {
                    guard.take()
                } else {
                    None
                }
            };
            if let Some(entry) = taken {
                entry.stop_and_fail(&err);
            } else {
                gate.fail(err.clone());
            }
            cleanup.completed = true;
            err
        };

        let port = match pick_free_loopback_port() {
            Ok(p) => p,
            Err(err) => return Err(fail_startup(&mut cleanup, err)),
        };
        let api_key = random_session_token();
        let mut cmd = match build_command(port, &api_key) {
            Ok(c) => c,
            Err(err) => return Err(fail_startup(&mut cleanup, err)),
        };
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let bin = cmd.get_program().to_string_lossy().into_owned();
                return Err(fail_startup(
                    &mut cleanup,
                    format!("Failed to start llama-server ({bin}): {e}"),
                ));
            }
        };

        let endpoint = LlamaEndpoint {
            base_url: format!("http://127.0.0.1:{port}/v1"),
            api_key: api_key.clone(),
            model_id: model_id.to_owned(),
            supports_vision,
        };

        {
            let mut guard = slot.lock().unwrap_or_else(|e| e.into_inner());
            if guard.as_ref().is_some_and(|e| e.matches_gate(&gate)) {
                *guard = Some(SlotEntry::Active(ManagedServer {
                    child,
                    model_id: model_id.to_owned(),
                    spec,
                    gate: Arc::clone(&gate),
                }));
            } else {
                drop(guard);
                let _ = child.kill();
                let _ = child.wait();
                let msg = "llama-server stopped before becoming ready".to_owned();
                gate.fail(msg.clone());
                cleanup.completed = true;
                return Err(msg);
            }
        }

        if let Err(err) = wait_for_llama_health(port, &api_key, slot, &gate).await {
            return Err(fail_startup(&mut cleanup, err));
        }

        let still_active = {
            let mut guard = slot.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(SlotEntry::Active(srv)) = guard.as_mut() {
                Arc::ptr_eq(&srv.gate, &gate) && srv.is_alive()
            } else {
                false
            }
        };
        if !still_active {
            return Err(fail_startup(
                &mut cleanup,
                "llama-server stopped before becoming ready".to_owned(),
            ));
        }

        gate.mark_ready(endpoint.clone());
        cleanup.completed = true;
        Ok(endpoint)
    }

    /// Ensures an on-device `llama-server` is running for chat (and optional multimodal projector).
    #[allow(clippy::too_many_arguments)]
    pub async fn ensure_chat_server(
        &self,
        model_id: &str,
        model_path: &Path,
        adapter_path: Option<&Path>,
        projector_path: Option<&Path>,
        context_tokens: u32,
        threads: u32,
        explicit_runtime: Option<&str>,
        app_bin: Option<&Path>,
    ) -> Result<LlamaEndpoint, String> {
        if !model_path.is_file() {
            return Err(format!(
                "Local GGUF model file is missing: {} (download it in Settings → AI)",
                model_path.display()
            ));
        }

        let effective_ctx = if context_tokens == 0 {
            DEFAULT_LOCAL_CONTEXT_TOKENS
        } else {
            context_tokens.clamp(2048, 131072)
        };
        let desired_proj = projector_path.map(Path::to_path_buf);
        let spec = ServerSpec {
            model_path: model_path.to_path_buf(),
            projector_path: desired_proj.clone(),
            context_tokens: effective_ctx,
        };

        Self::ensure_server_in_slot(
            &self.chat_server,
            model_id,
            spec,
            desired_proj.is_some(),
            |port, api_key| {
                let binary = find_llama_binary(
                    explicit_runtime,
                    app_bin,
                    &["llama-server", "brulion-llama-server"],
                )
                .ok_or_else(|| {
                    "On-device llama.cpp runtime (`llama-server`) was not found. Install llama.cpp or set its path in Settings → AI.".to_owned()
                })?;
                let compute_threads = effective_compute_threads(threads);
                let mut cmd = Command::new(&binary);
                cmd.arg("--host")
                    .arg("127.0.0.1")
                    .arg("--port")
                    .arg(port.to_string())
                    .arg("--api-key")
                    .arg(api_key)
                    .arg("--model")
                    .arg(model_path)
                    .arg("--ctx-size")
                    .arg(effective_ctx.to_string())
                    .arg("--threads")
                    .arg(compute_threads.to_string())
                    .arg("--jinja")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                if let Some(adapter) = adapter_path {
                    cmd.arg("--lora").arg(adapter);
                }
                if let Some(proj) = projector_path {
                    cmd.arg("--mmproj").arg(proj);
                }
                Ok(cmd)
            },
        )
        .await
    }

    pub fn stop_chat_server(&self) {
        stop_slot(
            &self.chat_server,
            "llama-server stopped before becoming ready",
        );
    }

    /// Ensures an on-device `llama-server --embedding --pooling mean` instance is running for
    /// neural semantic search (e.g. `multilingual-e5-small-q8_0.gguf`, 384-dim).
    pub async fn ensure_embedding_server(
        &self,
        model_id: &str,
        model_path: &Path,
        explicit_runtime: Option<&str>,
        app_bin: Option<&Path>,
    ) -> Result<LlamaEndpoint, String> {
        if !model_path.is_file() {
            return Err(format!(
                "Semantic GGUF model is not downloaded: {}",
                model_path.display()
            ));
        }

        let spec = ServerSpec {
            model_path: model_path.to_path_buf(),
            projector_path: None,
            context_tokens: 2048,
        };

        Self::ensure_server_in_slot(
            &self.embed_server,
            model_id,
            spec,
            false,
            |port, api_key| {
                let binary = find_llama_binary(
                    explicit_runtime,
                    app_bin,
                    &["llama-server", "brulion-llama-server"],
                )
                .ok_or_else(|| {
                    "On-device llama.cpp runtime (`llama-server`) was not found for neural embeddings."
                        .to_owned()
                })?;
                let threads = effective_compute_threads(0).min(4);
                let mut cmd = Command::new(&binary);
                cmd.arg("--host")
                    .arg("127.0.0.1")
                    .arg("--port")
                    .arg(port.to_string())
                    .arg("--api-key")
                    .arg(api_key)
                    .arg("--model")
                    .arg(model_path)
                    .arg("--embedding")
                    .arg("--pooling")
                    .arg("mean")
                    .arg("--ctx-size")
                    .arg("2048")
                    .arg("--threads")
                    .arg(threads.to_string())
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                Ok(cmd)
            },
        )
        .await
    }
}

async fn wait_for_llama_health(
    port: u16,
    api_key: &str,
    slot: &Mutex<Option<SlotEntry>>,
    gate: &Arc<ReadinessGate>,
) -> Result<(), String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(2))
        .build()
        .map_err(|e| format!("Health HTTP client error: {e}"))?;
    let url = format!("http://127.0.0.1:{port}/health");
    let deadline = Instant::now() + LLAMA_STARTUP_TIMEOUT;

    while Instant::now() < deadline {
        if !gate.is_starting() {
            return Err("llama-server stopped before becoming ready".to_owned());
        }
        {
            let mut guard = slot.lock().unwrap_or_else(|e| e.into_inner());
            match guard.as_mut() {
                Some(SlotEntry::Active(srv)) if Arc::ptr_eq(&srv.gate, gate) => {
                    if !srv.is_alive() {
                        return Err("llama-server exited before becoming ready".to_owned());
                    }
                }
                _ => {
                    return Err("llama-server stopped before becoming ready".to_owned());
                }
            }
        }
        if let Ok(resp) = client
            .get(&url)
            .header("Authorization", format!("Bearer {api_key}"))
            .send()
            .await
            && resp.status().is_success()
        {
            return Ok(());
        }
        let _ = tauri::async_runtime::spawn_blocking(|| {
            std::thread::sleep(Duration::from_millis(50));
        })
        .await;
    }

    Err("Timed out waiting for local llama-server to load the model".to_owned())
}

// ---------------------------------------------------------------------------
// Public IPC DTOs for Settings -> AI (Local LLM)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalLlmModelDto {
    pub id: String,
    pub name: String,
    pub label: String,
    pub maker: String,
    pub format: String,
    pub own: bool,
    pub sees: bool,
    pub thinks: bool,
    pub adapted: bool,
    pub bytes: u64,
    pub received_bytes: u64,
    pub installed: bool,
    pub active: bool,
    pub status: String,
    pub percent: u8,
    pub license: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub license_url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub file_path: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub projector_path: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub architecture: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub quantization: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub size_label: String,
    pub trained_context: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalLlmStatusDto {
    pub runtime_available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running_model_id: Option<String>,
    pub recommended_threads: u32,
    pub context_tokens: u32,
    pub active_model_id: String,
    pub projector_override: String,
    pub models_dir: String,
    pub models: Vec<LocalLlmModelDto>,
}

pub fn build_local_llm_status<R: Runtime>(app: &AppHandle<R>) -> Result<LocalLlmStatusDto, String> {
    build_local_llm_status_with_override(app, None)
}

pub fn build_local_llm_status_with_override<R: Runtime>(
    app: &AppHandle<R>,
    runtime_path_override: Option<&str>,
) -> Result<LocalLlmStatusDto, String> {
    let dir = models_dir_for(app, ModelKind::Llm)?;
    let app_bin = app_bin_dir(app);
    let runtime = app.state::<LocalLlamaRuntime>();
    let cfg = {
        let backend = app.state::<Mutex<AppBackend>>();
        let guard = backend.lock().unwrap_or_else(|e| e.into_inner());
        guard.ai_config()
    };

    let explicit = runtime_path_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            (!cfg.local_runtime_path.trim().is_empty()).then_some(cfg.local_runtime_path.trim())
        });
    let found_bin = find_llama_binary(
        explicit,
        app_bin.as_deref(),
        &["llama-server", "brulion-llama-server"],
    );
    let active_model_id = if !cfg.local_model_id.is_empty() {
        cfg.local_model_id.clone()
    } else {
        local_models()
            .first()
            .map(|m| m.id.clone())
            .unwrap_or_default()
    };

    let mut models = Vec::new();
    for m in local_models() {
        let installed = is_model_installed(&dir, m);
        let total = m.bytes().max(0) as u64;
        let received = model_received_bytes(&dir, m);
        let job = runtime.downloads.snapshot(ModelKind::Llm, &m.id);
        let (status, percent, err) = if let Some(j) = job {
            (j.status, j.percent, j.error)
        } else if installed {
            ("ready".to_owned(), 100, None)
        } else if received > 0 {
            ("paused".to_owned(), compute_percent(received, total), None)
        } else {
            ("missing".to_owned(), 0, None)
        };
        let (main_path, _, proj_path) =
            resolve_local_model_paths(&dir, m, &cfg.local_projector_path);
        models.push(LocalLlmModelDto {
            id: m.id.clone(),
            name: m.name.clone(),
            label: if m.label.is_empty() {
                m.name.clone()
            } else {
                m.label.clone()
            },
            maker: m.maker.clone(),
            format: m.format.clone(),
            own: false,
            sees: m.sees() || proj_path.is_some(),
            thinks: m.thinks,
            adapted: m.adapted(),
            bytes: total,
            received_bytes: received,
            installed,
            active: m.id == active_model_id,
            status,
            percent,
            license: m.license.clone(),
            license_url: m.license_url.clone(),
            file_path: if installed {
                main_path.to_string_lossy().into_owned()
            } else {
                String::new()
            },
            projector_path: proj_path
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
            architecture: String::new(),
            quantization: String::new(),
            size_label: String::new(),
            trained_context: m.trained_context,
            error: err,
        });
    }

    for own in load_own_models_in(&dir) {
        let lm = local_model_of(&own);
        let installed = is_model_installed(&dir, &lm);
        models.push(LocalLlmModelDto {
            id: own.id.clone(),
            name: own.name.clone(),
            label: own.name.clone(),
            maker: "Custom GGUF".to_owned(),
            format: own.format.clone(),
            own: true,
            sees: !own.projector.is_empty(),
            thinks: lm.thinks,
            adapted: false,
            bytes: (own.bytes + own.projector_bytes).max(0) as u64,
            received_bytes: (own.bytes + own.projector_bytes).max(0) as u64,
            installed,
            active: own.id == active_model_id,
            status: if installed {
                "ready".to_owned()
            } else {
                "missing".to_owned()
            },
            percent: if installed { 100 } else { 0 },
            license: "Custom".to_owned(),
            license_url: String::new(),
            file_path: own.path,
            projector_path: own.projector,
            architecture: own.architecture,
            quantization: own.quantization,
            size_label: own.size_label,
            trained_context: own.context_length,
            error: None,
        });
    }

    Ok(LocalLlmStatusDto {
        runtime_available: found_bin.is_some(),
        runtime_path: found_bin.map(|p| p.to_string_lossy().into_owned()),
        running_model_id: runtime.running_chat_model_id(),
        recommended_threads: effective_compute_threads(cfg.local_threads),
        context_tokens: if cfg.local_context_tokens == 0 {
            DEFAULT_LOCAL_CONTEXT_TOKENS
        } else {
            cfg.local_context_tokens
        },
        active_model_id,
        projector_override: cfg.local_projector_path,
        models_dir: dir.to_string_lossy().into_owned(),
        models,
    })
}

// ---------------------------------------------------------------------------
// Tauri Commands for Local LLM (`llama.cpp` / GGUF)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn ai_local_models_status<R: Runtime>(
    app: AppHandle<R>,
    runtime_path: Option<String>,
) -> Result<LocalLlmStatusDto, String> {
    build_local_llm_status_with_override(&app, runtime_path.as_deref())
}

#[tauri::command]
pub async fn ai_local_model_download<R: Runtime>(
    app: AppHandle<R>,
    model_id: String,
) -> Result<LocalModelProgressDto, String> {
    let dir = models_dir_for(&app, ModelKind::Llm)?;
    let model = local_model(model_id.trim())
        .ok_or_else(|| format!("Unknown curated local LLM model: {model_id}"))?
        .clone();
    let runtime = app.state::<LocalLlamaRuntime>();
    runtime
        .downloads
        .start_download(app.clone(), ModelKind::Llm, dir, model)
}

#[tauri::command]
pub async fn ai_local_model_pause<R: Runtime>(
    app: AppHandle<R>,
    model_id: String,
) -> Result<bool, String> {
    let runtime = app.state::<LocalLlamaRuntime>();
    Ok(runtime.downloads.pause(ModelKind::Llm, model_id.trim()))
}

#[tauri::command]
pub async fn ai_local_model_delete<R: Runtime>(
    app: AppHandle<R>,
    model_id: String,
) -> Result<LocalLlmStatusDto, String> {
    let dir = models_dir_for(&app, ModelKind::Llm)?;
    let trimmed = model_id.trim();
    let runtime = app.state::<LocalLlamaRuntime>();
    runtime.downloads.cancel_and_remove(ModelKind::Llm, trimmed);
    if runtime.running_chat_model_id().as_deref() == Some(trimmed) {
        runtime.stop_chat_server();
    }
    if let Some(m) = local_model(trimmed) {
        delete_curated_model_files(&dir, m, local_models())?;
    } else {
        remove_custom_gguf(&dir, trimmed)?;
    }
    build_local_llm_status(&app)
}

#[tauri::command]
pub async fn ai_local_model_add_custom<R: Runtime>(
    app: AppHandle<R>,
    path: String,
    name: Option<String>,
    projector_path: Option<String>,
) -> Result<LocalLlmStatusDto, String> {
    let dir = models_dir_for(&app, ModelKind::Llm)?;
    tauri::async_runtime::spawn_blocking(move || {
        inspect_and_add_custom_gguf(&dir, &path, name.as_deref(), projector_path.as_deref())
    })
    .await
    .map_err(|e| format!("Custom GGUF inspection task failed: {e}"))??;
    build_local_llm_status(&app)
}

#[tauri::command]
pub async fn ai_local_model_set_projector<R: Runtime>(
    app: AppHandle<R>,
    model_id: String,
    projector_path: Option<String>,
) -> Result<LocalLlmStatusDto, String> {
    let dir = models_dir_for(&app, ModelKind::Llm)?;
    let id = model_id.trim().to_owned();
    let proj = projector_path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        set_custom_model_projector(&dir, &id, proj.as_deref())
    })
    .await
    .map_err(|e| format!("Projector inspection task failed: {e}"))??;
    build_local_llm_status(&app)
}

#[tauri::command]
pub async fn ai_local_stop_server<R: Runtime>(app: AppHandle<R>) -> Result<bool, String> {
    let runtime = app.state::<LocalLlamaRuntime>();
    runtime.stop_all();
    Ok(true)
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn temp_dir(prefix: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!(
            "brulion-{prefix}-{}-{}",
            std::process::id(),
            LOCAL_AI_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn curated_catalog_exposes_multimodal_projector_model() {
        let models = local_models();
        assert!(!models.is_empty());
        let vl = models.iter().find(|m| m.sees());
        assert!(
            vl.is_some(),
            "expected at least one curated vision model with multimodal projector"
        );
        let vl = vl.unwrap();
        assert!(!vl.projector.name.is_empty());
        assert!(!vl.projector.sha256.is_empty());
    }

    #[test]
    fn sha256_file_hex_verifies_content_and_respects_cancel() {
        let dir = temp_dir("sha256");
        let file = dir.join("sample.bin");
        fs::write(&file, b"brulion-gguf").unwrap();

        let hex = sha256_file_hex(&file, None).unwrap();
        assert_eq!(hex.len(), 64);

        let cancelled = AtomicBool::new(true);
        let err = sha256_file_hex(&file, Some(&cancelled)).unwrap_err();
        assert_eq!(err, "paused");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn custom_gguf_rejects_non_gguf_file_cleanly() {
        let dir = temp_dir("bad-gguf");
        let bad = dir.join("fake.gguf");
        fs::write(&bad, b"not a gguf header").unwrap();

        let err = inspect_and_add_custom_gguf(&dir, bad.to_str().unwrap(), None, None).unwrap_err();
        assert!(
            err.to_lowercase().contains("gguf"),
            "expected gguf error message, got: {err}"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn delete_curated_model_preserves_shared_files() {
        let dir = temp_dir("shared-del");
        let m1 = LocalModel {
            id: "m1".into(),
            file: LocalFile {
                name: "shared.gguf".into(),
                bytes: 5,
                ..LocalFile::default()
            },
            adapter: LocalFile {
                name: "lora.gguf".into(),
                bytes: 4,
                ..LocalFile::default()
            },
            ..LocalModel::default()
        };
        let m2 = LocalModel {
            id: "m2".into(),
            file: LocalFile {
                name: "shared.gguf".into(),
                bytes: 5,
                ..LocalFile::default()
            },
            ..LocalModel::default()
        };
        fs::write(dir.join("shared.gguf"), b"12345").unwrap();
        fs::write(dir.join("lora.gguf"), b"1234").unwrap();
        fs::write(downloaded_marker(&dir, "m1"), b"ok").unwrap();
        fs::write(downloaded_marker(&dir, "m2"), b"ok").unwrap();

        delete_curated_model_files(&dir, &m1, &[m1.clone(), m2.clone()]).unwrap();
        assert!(!dir.join("lora.gguf").exists());
        assert!(
            dir.join("shared.gguf").exists(),
            "shared base model file must remain while m2 is installed"
        );

        delete_curated_model_files(&dir, &m2, &[m1, m2.clone()]).unwrap();
        assert!(!dir.join("shared.gguf").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn is_model_installed_requires_marker_non_empty_files_and_no_part_files() {
        let dir = temp_dir("installed-check");
        let model = LocalModel {
            id: "qwen-test".into(),
            file: LocalFile {
                name: "qwen.gguf".into(),
                bytes: 5,
                ..LocalFile::default()
            },
            ..LocalModel::default()
        };

        // File without completion marker must NOT be reported installed.
        fs::write(dir.join("qwen.gguf"), b"12345").unwrap();
        assert!(!is_model_installed(&dir, &model));

        // Marker + complete file -> installed.
        fs::write(downloaded_marker(&dir, "qwen-test"), b"ok\n").unwrap();
        assert!(is_model_installed(&dir, &model));

        // Lingering `.part` file -> NOT installed.
        fs::write(part_file(&dir, "qwen.gguf"), b"partial").unwrap();
        assert!(!is_model_installed(&dir, &model));
        let _ = fs::remove_file(part_file(&dir, "qwen.gguf"));

        // Zero-byte file with unknown expected size -> NOT installed.
        let unknown_size = LocalModel {
            id: "empty-test".into(),
            file: LocalFile {
                name: "empty.gguf".into(),
                bytes: 0,
                ..LocalFile::default()
            },
            ..LocalModel::default()
        };
        fs::write(dir.join("empty.gguf"), b"").unwrap();
        fs::write(downloaded_marker(&dir, "empty-test"), b"ok\n").unwrap();
        assert!(!is_model_installed(&dir, &unknown_size));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn download_manager_generation_prevents_stale_task_from_overwriting_resumed_download() {
        let mgr = ModelDownloadManager::default();
        let make_dto = |status: &str, pct: u8| LocalModelProgressDto {
            kind: ModelKind::Llm,
            model_id: "qwen-gen".to_owned(),
            status: status.to_owned(),
            received_bytes: u64::from(pct),
            total_bytes: 100,
            percent: pct,
            file_name: Some("qwen.gguf".to_owned()),
            error: None,
        };

        let (gen1, cancel1) = mgr.begin_job(make_dto("downloading", 10)).unwrap();
        assert!(mgr.is_current_generation(ModelKind::Llm, "qwen-gen", gen1));

        // Pause gen1 and immediately start gen2 (resumed download).
        assert!(mgr.pause(ModelKind::Llm, "qwen-gen"));
        assert!(cancel1.load(Ordering::Acquire));

        let (gen2, cancel2) = mgr.begin_job(make_dto("downloading", 15)).unwrap();
        assert!(gen2 > gen1);
        assert!(!cancel2.load(Ordering::Acquire));
        assert!(!mgr.is_current_generation(ModelKind::Llm, "qwen-gen", gen1));
        assert!(mgr.is_current_generation(ModelKind::Llm, "qwen-gen", gen2));

        // Stale gen1 finishing as "paused" or "error" must NOT overwrite gen2's "downloading".
        assert!(!mgr.update_progress_if_current(gen1, &make_dto("paused", 10)));
        assert!(!mgr.update_progress_if_current(gen1, &make_dto("error", 10)));
        mgr.clear_job(ModelKind::Llm, "qwen-gen", gen1);
        let snap = mgr.snapshot(ModelKind::Llm, "qwen-gen").unwrap();
        assert_eq!(snap.status, "downloading");
        assert_eq!(snap.percent, 15);

        // Current gen2 updates cleanly, and cancel_and_remove invalidates gen2 too.
        assert!(mgr.update_progress_if_current(gen2, &make_dto("verifying", 100)));
        assert_eq!(
            mgr.snapshot(ModelKind::Llm, "qwen-gen").unwrap().status,
            "verifying"
        );
        assert!(mgr.cancel_and_remove(ModelKind::Llm, "qwen-gen"));
        assert!(cancel2.load(Ordering::Acquire));
        assert!(!mgr.is_current_generation(ModelKind::Llm, "qwen-gen", gen2));
        assert!(mgr.snapshot(ModelKind::Llm, "qwen-gen").is_none());
    }

    #[cfg(unix)]
    pub(crate) struct MockLlamaFiles {
        pub(crate) _dir: PathBuf,
        pub(crate) bin_path: PathBuf,
        pub(crate) model_path: PathBuf,
        pub(crate) spawn_log: PathBuf,
        pub(crate) health_log: PathBuf,
        pub(crate) ready_file: PathBuf,
    }

    #[cfg(unix)]
    impl Drop for MockLlamaFiles {
        fn drop(&mut self) {
            if let Ok(contents) = fs::read_to_string(&self.spawn_log) {
                for line in contents.lines() {
                    if let Ok(pid) = line.trim().parse::<u32>() {
                        let _ = Command::new("kill")
                            .args(["-KILL", &pid.to_string()])
                            .status();
                    }
                }
            }
            let _ = fs::remove_dir_all(&self._dir);
        }
    }

    #[cfg(unix)]
    pub(crate) fn setup_mock_llama_server(prefix: &str) -> MockLlamaFiles {
        use std::os::unix::fs::PermissionsExt;

        let dir = temp_dir(prefix);
        let sub = dir.join("Narzędzia").join("żółw");
        fs::create_dir_all(&sub).unwrap();

        let model_path = dir.join("model-żółć.gguf");
        fs::write(&model_path, b"GGUF").unwrap();

        let spawn_log = dir.join("spawns.log");
        let health_log = dir.join("health.log");
        let ready_file = dir.join("ready.flag");
        let py_path = dir.join("mock_llama.py");
        let bin_path = sub.join("llama-server");

        let py_script = format!(
            r#"import http.server, json, os, signal, sys

port = 0
for i, a in enumerate(sys.argv):
    if a == "--port" and i + 1 < len(sys.argv):
        port = int(sys.argv[i + 1])

spawn_log = {spawn_log:?}
health_log = {health_log:?}
ready_file = {ready_file:?}

with open(spawn_log, "a", encoding="utf-8") as f:
    f.write(f"{{os.getpid()}}\n")
    f.flush()

class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/health":
            with open(health_log, "a", encoding="utf-8") as hf:
                hf.write("health\n")
                hf.flush()
            if os.path.exists(ready_file):
                body = json.dumps({{"status": "ok"}}).encode()
                self.send_response(200)
            else:
                body = json.dumps({{"error": {{"code": 503, "message": "Loading model"}}}}).encode()
                self.send_response(503)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
        else:
            self.send_response(404)
            self.end_headers()

    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0"))
        if length:
            self.rfile.read(length)
        if os.path.exists(ready_file):
            body = json.dumps({{"id": "1", "choices": [{{"message": {{"role": "assistant", "content": "ok"}}}}]}}).encode()
            self.send_response(200)
        else:
            body = json.dumps({{"error": {{"code": 503, "message": "Loading model"}}}}).encode()
            self.send_response(503)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, format, *args):
        pass

signal.signal(signal.SIGTERM, lambda *_: sys.exit(0))
server = http.server.ThreadingHTTPServer(("127.0.0.1", port), Handler)
server.serve_forever()
"#,
            spawn_log = spawn_log.to_string_lossy(),
            health_log = health_log.to_string_lossy(),
            ready_file = ready_file.to_string_lossy(),
        );
        fs::write(&py_path, py_script).unwrap();

        let sh_script = format!(
            "#!/bin/sh\nexec python3 '{}' \"$@\"\n",
            py_path.to_string_lossy().replace('\'', "'\\''")
        );
        fs::write(&bin_path, sh_script).unwrap();
        let mut perms = fs::metadata(&bin_path).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&bin_path, perms).unwrap();

        MockLlamaFiles {
            _dir: dir,
            bin_path,
            model_path,
            spawn_log,
            health_log,
            ready_file,
        }
    }

    #[cfg(unix)]
    pub(crate) fn is_pid_alive(pid: u32) -> bool {
        Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }

    #[cfg(unix)]
    #[test]
    fn concurrent_ensure_chat_server_waits_for_health_without_spawning_duplicates_or_returning_503()
    {
        if Command::new("python3").arg("--version").status().is_err() {
            return;
        }
        let mock = setup_mock_llama_server("concurrent-health");
        let runtime = Arc::new(LocalLlamaRuntime::default());
        let rt_str = mock.bin_path.to_string_lossy().into_owned();

        let (tx1, rx1) = std::sync::mpsc::channel();
        let (tx2, rx2) = std::sync::mpsc::channel();

        let rt1 = Arc::clone(&runtime);
        let model1 = mock.model_path.clone();
        let bin1 = rt_str.clone();
        let h1 = std::thread::spawn(move || {
            let res = tauri::async_runtime::block_on(rt1.ensure_chat_server(
                "qwen-test",
                &model1,
                None,
                None,
                4096,
                2,
                Some(&bin1),
                None,
            ));
            let _ = tx1.send(res);
        });

        // Wait until caller 1 has spawned the mock server and hit /health at least once (returning 503).
        let wait_deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < wait_deadline {
            let spawned = fs::read_to_string(&mock.spawn_log).unwrap_or_default();
            let health = fs::read_to_string(&mock.health_log).unwrap_or_default();
            if !spawned.trim().is_empty() && !health.trim().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }

        // Launch caller 2 concurrently while /health is still returning 503.
        let rt2 = Arc::clone(&runtime);
        let model2 = mock.model_path.clone();
        let bin2 = rt_str.clone();
        let h2 = std::thread::spawn(move || {
            let res = tauri::async_runtime::block_on(rt2.ensure_chat_server(
                "qwen-test",
                &model2,
                None,
                None,
                4096,
                2,
                Some(&bin2),
                None,
            ));
            let _ = tx2.send(res);
        });

        // Give caller 2 time to hit the readiness gate; neither caller may return before /health is 200.
        std::thread::sleep(Duration::from_millis(300));
        assert!(
            rx1.try_recv().is_err(),
            "caller 1 must wait for /health 200 before returning"
        );
        assert!(
            rx2.try_recv().is_err(),
            "caller 2 must wait on the readiness gate while /health returns 503 instead of returning early"
        );

        // Unblock /health -> 200 OK.
        fs::write(&mock.ready_file, b"ready\n").unwrap();

        let ep1 = rx1
            .recv_timeout(Duration::from_secs(5))
            .expect("caller 1 result")
            .expect("caller 1 endpoint");
        let ep2 = rx2
            .recv_timeout(Duration::from_secs(5))
            .expect("caller 2 result")
            .expect("caller 2 endpoint");

        h1.join().unwrap();
        h2.join().unwrap();

        assert_eq!(
            ep1, ep2,
            "both callers must receive the exact same endpoint"
        );

        let spawns: Vec<String> = fs::read_to_string(&mock.spawn_log)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect();
        assert_eq!(
            spawns.len(),
            1,
            "concurrent ensure_chat_server must spawn exactly one llama-server process, got: {spawns:?}"
        );

        // Both endpoints are immediately usable without 503.
        let client = reqwest::Client::new();
        for ep in [&ep1, &ep2] {
            let resp = tauri::async_runtime::block_on(
                client
                    .post(format!("{}/chat/completions", ep.base_url))
                    .header("Authorization", format!("Bearer {}", ep.api_key))
                    .header("Content-Type", "application/json")
                    .body(r#"{"messages":[]}"#)
                    .send(),
            )
            .expect("POST chat/completions");
            assert_eq!(resp.status(), reqwest::StatusCode::OK);
        }

        let pid: u32 = spawns[0].trim().parse().unwrap();
        assert!(is_pid_alive(pid));
        runtime.stop_all();
        assert!(!is_pid_alive(pid), "stop_all must terminate spawned server");
    }

    #[cfg(unix)]
    #[test]
    fn stop_all_terminates_running_local_server_cleanly() {
        if Command::new("python3").arg("--version").status().is_err() {
            return;
        }
        let mock = setup_mock_llama_server("stop-all");
        fs::write(&mock.ready_file, b"ready\n").unwrap();
        let runtime = LocalLlamaRuntime::default();
        let rt_str = mock.bin_path.to_string_lossy().into_owned();

        let ep = tauri::async_runtime::block_on(runtime.ensure_chat_server(
            "qwen-stop",
            &mock.model_path,
            None,
            None,
            4096,
            2,
            Some(&rt_str),
            None,
        ))
        .expect("server starts");
        assert!(ep.base_url.starts_with("http://127.0.0.1:"));
        assert_eq!(
            runtime.running_chat_model_id().as_deref(),
            Some("qwen-stop")
        );

        let pid: u32 = fs::read_to_string(&mock.spawn_log)
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        assert!(is_pid_alive(pid));

        runtime.stop_all();
        assert!(runtime.running_chat_model_id().is_none());
        assert!(
            !is_pid_alive(pid),
            "stop_all() must terminate the managed llama-server process"
        );
    }

    #[test]
    fn ai_local_models_status_respects_draft_runtime_path_override_and_polish_diacritics() {
        let dir = temp_dir("status-override");
        let persisted_dir = dir.join("saved");
        let draft_dir = dir.join("Narzędzia").join("ąćęłńóśźż");
        fs::create_dir_all(&persisted_dir).unwrap();
        fs::create_dir_all(&draft_dir).unwrap();

        let persisted_bin = persisted_dir.join("llama-server");
        let draft_bin = draft_dir.join("llama-server");
        fs::write(&persisted_bin, b"#!/bin/sh\n").unwrap();
        fs::write(&draft_bin, b"#!/bin/sh\n").unwrap();

        let app = tauri::test::mock_app();
        let backend = AppBackend::with_state_path_and_default_vault(
            Some(dir.join("config").join("shell-state.json")),
            Some(dir.join("Brulion")),
        );
        app.manage(Mutex::new(backend));
        app.manage(LocalLlamaRuntime::default());

        // 1. Before Save: persisted config is empty, draft path with Polish diacritics must override.
        let draft_str = draft_bin.to_string_lossy().into_owned();
        let before_save = tauri::async_runtime::block_on(ai_local_models_status(
            app.handle().clone(),
            Some(draft_str.clone()),
        ))
        .expect("status with draft override");
        assert!(before_save.runtime_available);
        assert_eq!(
            before_save.runtime_path.as_deref(),
            Some(draft_str.as_str()),
            "draft runtime path override must be reflected before Save"
        );

        // 2. Persist a different path, then check omitted/None (backward compatible) vs draft override.
        {
            let state = app.state::<Mutex<AppBackend>>();
            let mut guard = state.lock().unwrap();
            let mut cfg = guard.ai_config();
            cfg.local_runtime_path = persisted_bin.to_string_lossy().into_owned();
            guard.set_ai_config_persisted(cfg);
        }

        let persisted_str = persisted_bin.to_string_lossy().into_owned();
        let omitted =
            tauri::async_runtime::block_on(ai_local_models_status(app.handle().clone(), None))
                .expect("status with None");
        assert!(omitted.runtime_available);
        assert_eq!(
            omitted.runtime_path.as_deref(),
            Some(persisted_str.as_str()),
            "omitted override must preserve persisted cfg.local_runtime_path"
        );

        let blank_override = tauri::async_runtime::block_on(ai_local_models_status(
            app.handle().clone(),
            Some("   ".to_owned()),
        ))
        .expect("status with blank override");
        assert_eq!(
            blank_override.runtime_path.as_deref(),
            Some(persisted_str.as_str())
        );

        let overridden = tauri::async_runtime::block_on(ai_local_models_status(
            app.handle().clone(),
            Some(format!("  {draft_str}  ")),
        ))
        .expect("status with non-empty draft override");
        assert_eq!(
            overridden.runtime_path.as_deref(),
            Some(draft_str.as_str()),
            "explicit draft override must take precedence over persisted cfg.local_runtime_path"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn stop_all_while_starting_wakes_concurrent_waiters_and_kills_process() {
        if Command::new("python3").arg("--version").status().is_err() {
            return;
        }
        let mock = setup_mock_llama_server("stop-while-starting");
        let runtime = Arc::new(LocalLlamaRuntime::default());
        let rt_str = mock.bin_path.to_string_lossy().into_owned();

        let (tx1, rx1) = std::sync::mpsc::channel();
        let (tx2, rx2) = std::sync::mpsc::channel();

        for tx in [tx1, tx2] {
            let rt = Arc::clone(&runtime);
            let model = mock.model_path.clone();
            let bin = rt_str.clone();
            std::thread::spawn(move || {
                let res = tauri::async_runtime::block_on(rt.ensure_chat_server(
                    "qwen-cancel",
                    &model,
                    None,
                    None,
                    4096,
                    2,
                    Some(&bin),
                    None,
                ));
                let _ = tx.send(res);
            });
        }

        // Wait until the server is spawned and stuck returning 503 on /health.
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if !fs::read_to_string(&mock.spawn_log)
                .unwrap_or_default()
                .trim()
                .is_empty()
                && !fs::read_to_string(&mock.health_log)
                    .unwrap_or_default()
                    .trim()
                    .is_empty()
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }

        let pid: u32 = fs::read_to_string(&mock.spawn_log)
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        assert!(is_pid_alive(pid));

        // Stop mid-startup: must not wait for 30s timeout and must wake both callers with Err.
        let stop_started = Instant::now();
        runtime.stop_all();
        assert!(
            stop_started.elapsed() < Duration::from_secs(2),
            "stop_all must not block on startup health polling"
        );

        let r1 = rx1
            .recv_timeout(Duration::from_secs(2))
            .expect("caller 1 wakes promptly");
        let r2 = rx2
            .recv_timeout(Duration::from_secs(2))
            .expect("caller 2 wakes promptly");
        assert!(r1.is_err(), "caller 1 must fail when stopped mid-startup");
        assert!(r2.is_err(), "caller 2 must fail when stopped mid-startup");
        assert!(
            !is_pid_alive(pid),
            "process spawned during startup must be terminated"
        );
    }
}
