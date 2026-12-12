//! On-device Whisper speech recognition, automatic voice-note transcription, and real-time live
//! dictation powered by [`brulion_speech`] (`speech_models`, `SPEECH_LANGUAGES`,
//! `spoken_segments`, `LiveWindows`, `speech_threads`) and [`brulion_media::transcript`].

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use brulion_ai::cpus::{compute_cores, cpu_cores_here};
use brulion_media::transcript::{place_timed_transcript, place_transcript, transcript_text};
use brulion_speech::{
    LiveWindows, SPEECH_LANGUAGES, Segment, known_language, speech_model, speech_models,
    speech_threads, spoken_segments,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::backend::AppBackend;
use crate::local_ai::{
    LocalLlamaRuntime, LocalModelProgressDto, ModelKind, app_bin_dir, delete_curated_model_files,
    find_llama_binary, is_model_installed, model_received_bytes, models_dir_for,
};
use crate::paths::{resolve_entry, validate_root};

/// Event emitted while transcribing a voice-note attachment.
pub const SPEECH_PROGRESS_EVENT: &str = "brulion://speech-progress";

/// Event emitted as live dictation sessions commit/update recognized text.
pub const DICTATION_UPDATE_EVENT: &str = "brulion://dictation-update";

static SPEECH_SEQ: AtomicU64 = AtomicU64::new(1);

// ---------------------------------------------------------------------------
// Public DTOs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeechModelInfoDto {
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
pub struct SpeechModelsStatusDto {
    pub runtime_available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_path: Option<String>,
    pub recommended_threads: i32,
    pub languages: Vec<String>,
    pub models_dir: String,
    pub models: Vec<SpeechModelInfoDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeechProgressEventDto {
    pub path: String,
    pub percent: u8,
    pub stage: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeechSegmentDto {
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeechTranscribeResultDto {
    pub ok: bool,
    pub path: String,
    pub language: String,
    pub model_id: String,
    pub text: String,
    pub segments: Vec<SpeechSegmentDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_page_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictationSessionStartDto {
    pub session_id: String,
    pub language: String,
    pub model_id: String,
    pub runtime_available: bool,
    pub model_installed: bool,
    pub sample_rate: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictationUpdateDto {
    pub session_id: String,
    pub active: bool,
    pub language: String,
    pub committed: String,
    pub provisional: String,
    pub text: String,
    pub level: f32,
    pub recorded_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

// ---------------------------------------------------------------------------
// Live Dictation Runtime (`brulion_speech::LiveWindows`)
// ---------------------------------------------------------------------------

struct DictationSession {
    language: String,
    model_path: Option<PathBuf>,
    whisper_bin: Option<PathBuf>,
    live: LiveWindows,
}

#[derive(Default)]
pub struct SpeechDictationRuntime {
    sessions: Mutex<HashMap<String, Arc<Mutex<DictationSession>>>>,
}

/// Maps legacy short Whisper names (`tiny`/`base`/`small`/`medium`/`large`) and canonical
/// `brulion-speech` model ids (`whisper-base`, `whisper-small`, `whisper-large-v3-turbo`) to a
/// canonical model from [`brulion_speech::speech_models`].
pub fn canonical_speech_model_id(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "base" | "tiny" | "whisper-base" => "whisper-base",
        "large" | "medium" | "large-v3-turbo" | "whisper-large-v3-turbo" => {
            "whisper-large-v3-turbo"
        }
        _ => "whisper-small",
    }
}

fn find_whisper_binary(app_bin: Option<&Path>) -> Option<PathBuf> {
    find_llama_binary(
        None,
        app_bin,
        &[
            "whisper-cli",
            "brulion-whisper-cli",
            "whisper-cpp",
            "whisper",
        ],
    )
}

fn find_ffmpeg_binary(app_bin: Option<&Path>) -> Option<PathBuf> {
    find_llama_binary(None, app_bin, &["ffmpeg"])
}

pub fn recommended_speech_threads() -> i32 {
    let cores = cpu_cores_here();
    let fast = compute_cores(&cores).len() as i32;
    let total = std::thread::available_parallelism()
        .map(|n| n.get() as i32)
        .unwrap_or(4);
    speech_threads(fast.max(1), total.max(1), 0.0)
}

/// Encodes mono f32 samples (`[-1.0, 1.0]`) at `sample_rate` Hz into a standard 16-bit PCM WAV
/// file (16 kHz mono resampled linearly when `sample_rate != 16_000`) for `whisper-cli`.
pub fn write_pcm16_wav_16khz(path: &Path, samples: &[f32], sample_rate: i32) -> Result<(), String> {
    let src_rate = sample_rate.max(8_000) as usize;
    let dst_rate = 16_000usize;
    let resampled: Vec<i16> = if samples.is_empty() {
        Vec::new()
    } else if src_rate == dst_rate {
        samples
            .iter()
            .map(|&s| (s.clamp(-1.0, 1.0) * 32767.0).round() as i16)
            .collect()
    } else {
        let out_len = ((samples.len() as u64).saturating_mul(dst_rate as u64) / src_rate as u64)
            .max(1) as usize;
        let ratio = src_rate as f64 / dst_rate as f64;
        (0..out_len)
            .map(|i| {
                let pos = i as f64 * ratio;
                let idx = (pos as usize).min(samples.len().saturating_sub(1));
                let next = (idx + 1).min(samples.len().saturating_sub(1));
                let frac = (pos - idx as f64) as f32;
                let val = samples[idx] * (1.0 - frac) + samples[next] * frac;
                (val.clamp(-1.0, 1.0) * 32767.0).round() as i16
            })
            .collect()
    };

    let data_bytes = (resampled.len() * 2) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    let mut f = File::create(path)
        .map_err(|e| format!("Cannot create temporary WAV {}: {e}", path.display()))?;
    let write_err = |e: std::io::Error| format!("WAV write failed: {e}");
    f.write_all(b"RIFF").map_err(write_err)?;
    f.write_all(&riff_size.to_le_bytes()).map_err(write_err)?;
    f.write_all(b"WAVEfmt ").map_err(write_err)?;
    f.write_all(&16u32.to_le_bytes()).map_err(write_err)?; // PCM chunk size
    f.write_all(&1u16.to_le_bytes()).map_err(write_err)?; // PCM format
    f.write_all(&1u16.to_le_bytes()).map_err(write_err)?; // mono
    f.write_all(&(dst_rate as u32).to_le_bytes())
        .map_err(write_err)?;
    f.write_all(&((dst_rate * 2) as u32).to_le_bytes())
        .map_err(write_err)?;
    f.write_all(&2u16.to_le_bytes()).map_err(write_err)?; // block align
    f.write_all(&16u16.to_le_bytes()).map_err(write_err)?; // bits per sample
    f.write_all(b"data").map_err(write_err)?;
    f.write_all(&data_bytes.to_le_bytes()).map_err(write_err)?;
    for sample in resampled {
        f.write_all(&sample.to_le_bytes()).map_err(write_err)?;
    }
    f.flush().map_err(write_err)?;
    Ok(())
}

/// Parses `whisper-cli -oj` JSON output into filtered [`brulion_speech::Segment`]s using
/// [`brulion_speech::spoken_segments`].
pub fn parse_whisper_json_segments(raw_json: &[u8]) -> Result<Vec<Segment>, String> {
    let val: serde_json::Value = serde_json::from_slice(raw_json)
        .map_err(|e| format!("Cannot parse whisper-cli JSON output: {e}"))?;
    let mut raw_segments = Vec::new();
    if let Some(list) = val
        .get("transcription")
        .and_then(serde_json::Value::as_array)
    {
        for item in list {
            let text = item
                .get("text")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .trim();
            if text.is_empty() {
                continue;
            }
            let start_ms = item
                .pointer("/offsets/from")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0);
            let end_ms = item
                .pointer("/offsets/to")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(start_ms);
            raw_segments.push(Segment::new(start_ms, end_ms, text));
        }
    }
    Ok(spoken_segments(&raw_segments))
}

fn run_whisper_cli_on_wav(
    whisper_bin: &Path,
    model_path: &Path,
    wav_path: &Path,
    language: &str,
    threads: i32,
) -> Result<Vec<Segment>, String> {
    let seq = SPEECH_SEQ.fetch_add(1, Ordering::Relaxed);
    let out_prefix =
        std::env::temp_dir().join(format!("brulion-whisper-{}-{seq}", std::process::id()));
    let json_path = PathBuf::from(format!("{}.json", out_prefix.display()));

    let mut cmd = Command::new(whisper_bin);
    cmd.arg("-m")
        .arg(model_path)
        .arg("-f")
        .arg(wav_path)
        .arg("-t")
        .arg(threads.clamp(1, 8).to_string())
        .arg("-oj")
        .arg("-of")
        .arg(&out_prefix)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    if language != "auto" {
        cmd.arg("-l").arg(language);
    }

    let output = cmd
        .output()
        .map_err(|e| format!("Failed to run whisper-cli ({}): {e}", whisper_bin.display()))?;

    let result = if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(format!(
            "whisper-cli failed ({}): {}",
            output.status,
            stderr.trim()
        ))
    } else {
        match fs::read(&json_path) {
            Ok(bytes) => parse_whisper_json_segments(&bytes),
            Err(e) => Err(format!(
                "whisper-cli did not produce expected JSON {}: {e}",
                json_path.display()
            )),
        }
    };
    let _ = fs::remove_file(&json_path);
    result
}

/// Decodes base64 little-endian `f32` PCM samples from the webview AudioWorklet / ScriptProcessor.
pub fn decode_f32_pcm_b64(encoded: &str) -> Result<Vec<f32>, String> {
    let bytes = decode_base64_simple(encoded)?;
    if !bytes.len().is_multiple_of(4) {
        return Err("PCM buffer length must be a multiple of 4 bytes (f32)".to_owned());
    }
    let mut out = Vec::with_capacity(bytes.len() / 4);
    let (chunks, _) = bytes.as_chunks::<4>();
    for &chunk in chunks {
        out.push(f32::from_le_bytes(chunk));
    }
    Ok(out)
}

fn decode_base64_simple(input: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity((input.len() * 3) / 4);
    let mut buf = 0u32;
    let mut bits = 0u8;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' | b' ' | b'\t' => continue,
            _ => return Err("Invalid base64 character in PCM audio payload".to_owned()),
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Ok(out)
}

pub fn build_speech_models_status<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<SpeechModelsStatusDto, String> {
    let dir = models_dir_for(app, ModelKind::Speech)?;
    let app_bin = app_bin_dir(app);
    let runtime_bin = find_whisper_binary(app_bin.as_deref());
    let dl = &app.state::<LocalLlamaRuntime>().downloads;

    let models = speech_models()
        .iter()
        .map(|m| {
            let installed = is_model_installed(&dir, m);
            let total = m.bytes().max(0) as u64;
            let received = model_received_bytes(&dir, m);
            let job = dl.snapshot(ModelKind::Speech, &m.id);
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
            SpeechModelInfoDto {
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

    Ok(SpeechModelsStatusDto {
        runtime_available: runtime_bin.is_some(),
        runtime_path: runtime_bin.map(|p| p.to_string_lossy().into_owned()),
        recommended_threads: recommended_speech_threads(),
        languages: SPEECH_LANGUAGES.iter().map(|s| (*s).to_owned()).collect(),
        models_dir: dir.to_string_lossy().into_owned(),
        models,
    })
}

// ---------------------------------------------------------------------------
// Tauri Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn speech_models_status<R: Runtime>(
    app: AppHandle<R>,
) -> Result<SpeechModelsStatusDto, String> {
    build_speech_models_status(&app)
}

#[tauri::command]
pub async fn speech_model_download<R: Runtime>(
    app: AppHandle<R>,
    model_id: String,
) -> Result<LocalModelProgressDto, String> {
    let dir = models_dir_for(&app, ModelKind::Speech)?;
    let canon = canonical_speech_model_id(&model_id);
    let model = speech_model(canon)
        .ok_or_else(|| format!("Unknown Whisper model: {model_id}"))?
        .clone();
    let runtime = app.state::<LocalLlamaRuntime>();
    runtime
        .downloads
        .start_download(app.clone(), ModelKind::Speech, dir, model)
}

#[tauri::command]
pub async fn speech_model_pause<R: Runtime>(
    app: AppHandle<R>,
    model_id: String,
) -> Result<bool, String> {
    let canon = canonical_speech_model_id(&model_id);
    let runtime = app.state::<LocalLlamaRuntime>();
    Ok(runtime.downloads.pause(ModelKind::Speech, canon))
}

#[tauri::command]
pub async fn speech_model_delete<R: Runtime>(
    app: AppHandle<R>,
    model_id: String,
) -> Result<SpeechModelsStatusDto, String> {
    let dir = models_dir_for(&app, ModelKind::Speech)?;
    let canon = canonical_speech_model_id(&model_id);
    let runtime = app.state::<LocalLlamaRuntime>();
    runtime
        .downloads
        .cancel_and_remove(ModelKind::Speech, canon);
    if let Some(m) = speech_model(canon) {
        delete_curated_model_files(&dir, m, speech_models())?;
    }
    build_speech_models_status(&app)
}

/// Automatically transcribes a vault voice-note/video attachment using on-device Whisper
/// (`brulion-speech` + `whisper-cli`) and saves the timestamped transcript into the note via
/// [`brulion_media::transcript::place_transcript`].
#[tauri::command]
pub async fn speech_transcribe_file<R: Runtime>(
    app: AppHandle<R>,
    path: String,
    language: Option<String>,
    model_id: Option<String>,
    save_to_note: Option<bool>,
) -> Result<SpeechTranscribeResultDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let lang = known_language(language.as_deref().unwrap_or("auto"));
        let canon = canonical_speech_model_id(model_id.as_deref().unwrap_or("whisper-small"));
        let model =
            speech_model(canon).ok_or_else(|| format!("Unknown Whisper model '{canon}'"))?;
        let dir = models_dir_for(&app_for_work, ModelKind::Speech)?;
        let model_path = dir.join(&model.file.name);
        if !model_path.is_file() {
            return Ok(SpeechTranscribeResultDto {
                ok: false,
                path,
                language: lang,
                model_id: canon.to_owned(),
                text: String::new(),
                segments: Vec::new(),
                saved_page_id: None,
                error: Some("Whisper model is not downloaded yet (Settings → Media).".to_owned()),
            });
        }

        let app_bin = app_bin_dir(&app_for_work);
        let Some(whisper_bin) = find_whisper_binary(app_bin.as_deref()) else {
            return Ok(SpeechTranscribeResultDto {
                ok: false,
                path,
                language: lang,
                model_id: canon.to_owned(),
                text: String::new(),
                segments: Vec::new(),
                saved_page_id: None,
                error: Some(
                    "On-device whisper.cpp runtime (`whisper-cli`) was not found on this machine."
                        .to_owned(),
                ),
            });
        };

        let vault_root = {
            let state = app_for_work.state::<Mutex<AppBackend>>();
            let backend = state.lock().unwrap_or_else(|e| e.into_inner());
            backend
                .active_vault_path()
                .map(str::to_owned)
                .ok_or_else(|| "No active vault is open".to_owned())?
        };
        let _canon_root = validate_root(&vault_root)?;
        let resolved_media = resolve_entry(&vault_root, path.trim())?;
        let abs_media = resolved_media.abs;
        if !abs_media.is_file() {
            return Err(format!("Attachment not found: {path}"));
        }

        let _ = app_for_work.emit(
            SPEECH_PROGRESS_EVENT,
            &SpeechProgressEventDto {
                path: path.clone(),
                percent: 15,
                stage: "preparing".to_owned(),
                error: None,
            },
        );

        let mut temp_wav: Option<PathBuf> = None;
        let wav_to_use = if abs_media
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("wav"))
        {
            abs_media.clone()
        } else if let Some(ffmpeg) = find_ffmpeg_binary(app_bin.as_deref()) {
            let seq = SPEECH_SEQ.fetch_add(1, Ordering::Relaxed);
            let wav = std::env::temp_dir().join(format!(
                "brulion-speech-in-{}-{seq}.wav",
                std::process::id()
            ));
            let status = Command::new(ffmpeg)
                .args([
                    "-y",
                    "-i",
                    &abs_media.to_string_lossy(),
                    "-ar",
                    "16000",
                    "-ac",
                    "1",
                    "-c:a",
                    "pcm_s16le",
                    &wav.to_string_lossy(),
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            match status {
                Ok(s) if s.success() && wav.is_file() => {
                    temp_wav = Some(wav.clone());
                    wav
                }
                _ => abs_media.clone(),
            }
        } else {
            abs_media.clone()
        };

        let _ = app_for_work.emit(
            SPEECH_PROGRESS_EVENT,
            &SpeechProgressEventDto {
                path: path.clone(),
                percent: 45,
                stage: "transcribing".to_owned(),
                error: None,
            },
        );

        let threads = recommended_speech_threads();
        let segments_res =
            run_whisper_cli_on_wav(&whisper_bin, &model_path, &wav_to_use, &lang, threads);
        if let Some(tmp) = temp_wav {
            let _ = fs::remove_file(tmp);
        }

        let segments = match segments_res {
            Ok(s) => s,
            Err(err) => {
                let _ = app_for_work.emit(
                    SPEECH_PROGRESS_EVENT,
                    &SpeechProgressEventDto {
                        path: path.clone(),
                        percent: 0,
                        stage: "error".to_owned(),
                        error: Some(err.clone()),
                    },
                );
                return Ok(SpeechTranscribeResultDto {
                    ok: false,
                    path,
                    language: lang,
                    model_id: canon.to_owned(),
                    text: String::new(),
                    segments: Vec::new(),
                    saved_page_id: None,
                    error: Some(err),
                });
            }
        };

        let raw_texts: Vec<&str> = segments.iter().map(|s| s.text.as_str()).collect();
        let formatted = transcript_text(&raw_texts);
        let mut saved_page_id = None;
        if save_to_note.unwrap_or(true) && !formatted.trim().is_empty() {
            let stem = Path::new(path.trim())
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Transcript");
            let state = app_for_work.state::<Mutex<AppBackend>>();
            let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
            if let Ok(created) = backend.dispatch(
                "page.create",
                serde_json::json!({ "title": format!("Transcript — {stem}") }),
            ) && let Some(pid) = created.get("id").and_then(serde_json::Value::as_str)
            {
                let initial = format!("# Transcript — {stem}\n\n![{stem}]({})\n", path.trim());
                let body = place_timed_transcript(&initial, path.trim(), None, &segments, None)
                    .or_else(|| place_transcript(&initial, path.trim(), None, &formatted))
                    .map(|placed| placed.content)
                    .unwrap_or_else(|| format!("{initial}\n{formatted}\n"));
                let _ = backend.dispatch(
                    "page.write",
                    serde_json::json!({ "pageId": pid, "content": body }),
                );
                for ev in backend.drain_events() {
                    let _ = app_for_work.emit(crate::rpc::SHELL_EVENT, &ev);
                }
                saved_page_id = Some(pid.to_owned());
            }
        }

        let _ = app_for_work.emit(
            SPEECH_PROGRESS_EVENT,
            &SpeechProgressEventDto {
                path: path.clone(),
                percent: 100,
                stage: "done".to_owned(),
                error: None,
            },
        );

        let dto_segments = segments
            .into_iter()
            .map(|s| SpeechSegmentDto {
                start_ms: s.start_ms,
                end_ms: s.end_ms,
                text: s.text,
            })
            .collect();

        Ok(SpeechTranscribeResultDto {
            ok: true,
            path,
            language: lang,
            model_id: canon.to_owned(),
            text: formatted,
            segments: dto_segments,
            saved_page_id,
            error: None,
        })
    })
    .await
    .map_err(|e| format!("Whisper transcription task failed: {e}"))?
}

/// Starts a live editor dictation session backed by [`brulion_speech::LiveWindows`].
#[tauri::command]
pub async fn speech_dictation_start<R: Runtime>(
    app: AppHandle<R>,
    language: Option<String>,
    model_id: Option<String>,
    sample_rate: Option<i32>,
) -> Result<DictationSessionStartDto, String> {
    let dir = models_dir_for(&app, ModelKind::Speech)?;
    let lang = known_language(language.as_deref().unwrap_or("auto"));
    let canon = canonical_speech_model_id(model_id.as_deref().unwrap_or("whisper-small"));
    let rate = sample_rate.unwrap_or(16_000).clamp(8_000, 96_000);
    let model = speech_model(canon);
    let model_path = model
        .map(|m| dir.join(&m.file.name))
        .filter(|p| p.is_file());
    let whisper_bin = find_whisper_binary(app_bin_dir(&app).as_deref());

    let session_id = format!("dict-{}", SPEECH_SEQ.fetch_add(1, Ordering::Relaxed));
    let session = Arc::new(Mutex::new(DictationSession {
        language: lang.clone(),
        model_path: model_path.clone(),
        whisper_bin: whisper_bin.clone(),
        live: LiveWindows::new(rate),
    }));

    let runtime = app.state::<SpeechDictationRuntime>();
    {
        let mut guard = runtime.sessions.lock().unwrap_or_else(|e| e.into_inner());
        guard.insert(session_id.clone(), session);
    }

    Ok(DictationSessionStartDto {
        session_id,
        language: lang,
        model_id: canon.to_owned(),
        runtime_available: whisper_bin.is_some(),
        model_installed: model_path.is_some(),
        sample_rate: rate,
    })
}

/// Feeds a chunk of mono `f32` PCM samples (base64 little-endian) into a live dictation session,
/// running [`brulion_speech::LiveWindows`] sliding-window transcription whenever a window is due.
#[tauri::command]
pub async fn speech_dictation_push_pcm<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
    pcm_f32_b64: String,
) -> Result<DictationUpdateDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let samples = decode_f32_pcm_b64(&pcm_f32_b64)?;
        let rms = if samples.is_empty() {
            0.0f32
        } else {
            let sq: f32 = samples.iter().map(|s| s * s).sum();
            (sq / samples.len() as f32).sqrt().min(1.0)
        };

        let runtime = app_for_work.state::<SpeechDictationRuntime>();
        let session_arc = {
            let guard = runtime.sessions.lock().unwrap_or_else(|e| e.into_inner());
            guard
                .get(session_id.trim())
                .cloned()
                .ok_or_else(|| format!("Unknown dictation session: {session_id}"))?
        };

        let (window_opt, lang, rate, whisper_bin, model_path, committed, provisional, text, rec_ms) = {
            let mut sess = session_arc.lock().unwrap_or_else(|e| e.into_inner());
            sess.live.append(&samples);
            let win = if sess.live.due() {
                let w = sess.live.take();
                if !w.is_null() { Some(w) } else { None }
            } else {
                None
            };
            (
                win,
                sess.language.clone(),
                sess.live.sample_rate(),
                sess.whisper_bin.clone(),
                sess.model_path.clone(),
                sess.live.committed().to_owned(),
                sess.live.tentative().to_owned(),
                sess.live.text(),
                sess.live.recorded_ms(),
            )
        };

        let mut final_committed = committed;
        let mut final_provisional = provisional;
        let mut final_text = text;
        let mut err_msg = None;

        if let Some(win) = window_opt
            && let (Some(bin), Some(mp)) = (whisper_bin, model_path)
        {
            let seq = SPEECH_SEQ.fetch_add(1, Ordering::Relaxed);
            let wav = std::env::temp_dir().join(format!(
                "brulion-live-win-{}-{seq}.wav",
                std::process::id()
            ));
            if let Ok(()) = write_pcm16_wav_16khz(&wav, &win.samples, rate) {
                match run_whisper_cli_on_wav(&bin, &mp, &wav, &lang, recommended_speech_threads()) {
                    Ok(segs) => {
                        let mut sess = session_arc.lock().unwrap_or_else(|e| e.into_inner());
                        sess.live.heard(&win, &segs);
                        final_committed = sess.live.committed().to_owned();
                        final_provisional = sess.live.tentative().to_owned();
                        final_text = sess.live.text();
                    }
                    Err(e) => {
                        err_msg = Some(e);
                    }
                }
                let _ = fs::remove_file(&wav);
            }
        }

        let update = DictationUpdateDto {
            session_id: session_id.trim().to_owned(),
            active: true,
            language: lang,
            committed: final_committed,
            provisional: final_provisional,
            text: final_text,
            level: rms,
            recorded_ms: rec_ms,
            error: err_msg,
        };
        let _ = app_for_work.emit(DICTATION_UPDATE_EVENT, &update);
        Ok(update)
    })
    .await
    .map_err(|e| format!("Dictation PCM task failed: {e}"))?
}

/// Stops an active live dictation session and returns the final stitched transcript.
#[tauri::command]
pub async fn speech_dictation_stop<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
) -> Result<DictationUpdateDto, String> {
    let runtime = app.state::<SpeechDictationRuntime>();
    let removed = {
        let mut guard = runtime.sessions.lock().unwrap_or_else(|e| e.into_inner());
        guard.remove(session_id.trim())
    };
    let Some(session_arc) = removed else {
        return Ok(DictationUpdateDto {
            session_id,
            active: false,
            language: "auto".to_owned(),
            committed: String::new(),
            provisional: String::new(),
            text: String::new(),
            level: 0.0,
            recorded_ms: 0,
            error: None,
        });
    };
    let sess = session_arc.lock().unwrap_or_else(|e| e.into_inner());
    let update = DictationUpdateDto {
        session_id: session_id.trim().to_owned(),
        active: false,
        language: sess.language.clone(),
        committed: sess.live.committed().to_owned(),
        provisional: sess.live.tentative().to_owned(),
        text: sess.live.text(),
        level: 0.0,
        recorded_ms: sess.live.recorded_ms(),
        error: None,
    };
    let _ = app.emit(DICTATION_UPDATE_EVENT, &update);
    Ok(update)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whisper_json_parser_filters_hallucinations_via_brulion_speech() {
        let raw = r#"{
            "transcription": [
                { "offsets": { "from": 0, "to": 1200 }, "text": " [BLANK_AUDIO] " },
                { "offsets": { "from": 1200, "to": 3500 }, "text": " Kupić mleko i chleb " },
                { "offsets": { "from": 3500, "to": 4200 }, "text": " Subtitles by Amara " }
            ]
        }"#
        .as_bytes();
        let segs = parse_whisper_json_segments(raw).unwrap();
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].text, "Kupić mleko i chleb");
        assert_eq!(segs[0].start_ms, 1200);
        assert_eq!(segs[0].end_ms, 3500);
    }

    #[test]
    fn canonical_model_id_maps_legacy_and_canonical_names() {
        assert_eq!(canonical_speech_model_id("tiny"), "whisper-base");
        assert_eq!(canonical_speech_model_id("base"), "whisper-base");
        assert_eq!(canonical_speech_model_id("small"), "whisper-small");
        assert_eq!(
            canonical_speech_model_id("medium"),
            "whisper-large-v3-turbo"
        );
        assert_eq!(
            canonical_speech_model_id("whisper-large-v3-turbo"),
            "whisper-large-v3-turbo"
        );
    }

    #[test]
    fn wav_encoder_writes_valid_riff_header_and_resamples() {
        let dir = std::env::temp_dir().join(format!("brulion-wav-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("out.wav");
        let samples = vec![0.0f32, 0.5, -0.5, 0.25, 0.0, -0.25];
        write_pcm16_wav_16khz(&path, &samples, 48_000).unwrap();
        let bytes = fs::read(&path).unwrap();
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        assert!(bytes.len() >= 44 + 4);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn wav_encoder_handles_empty_samples_without_panicking() {
        let dir =
            std::env::temp_dir().join(format!("brulion-wav-empty-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        for rate in [16_000, 44_100, 48_000] {
            let path = dir.join(format!("empty-{rate}.wav"));
            write_pcm16_wav_16khz(&path, &[], rate).expect("empty WAV must succeed");
            let bytes = fs::read(&path).expect("read empty WAV");
            assert_eq!(bytes.len(), 44, "empty WAV header must be exactly 44 bytes");
            assert_eq!(&bytes[0..4], b"RIFF");
            assert_eq!(&bytes[8..12], b"WAVE");
            assert_eq!(&bytes[36..40], b"data");
            assert_eq!(u32::from_le_bytes(bytes[40..44].try_into().unwrap()), 0);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn live_windows_commits_speech_and_deduplicates_seam() {
        let mut live = LiveWindows::new(16_000);
        let chunk = vec![0.05f32; 16_000 * 4];
        live.append(&chunk);
        assert!(live.due());
        let win = live.take();
        assert!(!win.is_null());
        live.heard(&win, &[Segment::new(0, 3500, "Zrób notatkę ze spotkania")]);
        assert!(live.text().contains("Zrób notatkę ze spotkania"));
    }
}
