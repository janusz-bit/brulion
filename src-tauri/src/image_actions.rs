//! Vault-jailed native image actions: copy a notebook image to the OS clipboard, share it via
//! the Android Sharesheet, save a lossless copy via a desktop Save dialog, or reveal it in the
//! host file manager.
//!
//! Security boundary: every command accepts only a vault-relative path (`rel_path`) and resolves
//! it lexically and canonically inside the currently active vault root (`AppBackend::active_vault_path`),
//! rejecting `..` traversal, symlink escapes, hidden internal directories (`.brulion/`, `.git/`),
//! and non-image files before any platform clipboard, share, copy, or file-manager operation runs.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use brulion_publish::selection::is_hidden_path;
use brulion_qt::base64;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime};

use crate::backend::AppBackend;
use crate::paths::{io_err, normalize_root_str, resolve_entry, validate_root};

/// Maximum image file size accepted for clipboard copy (64 MiB).
const MAX_CLIPBOARD_IMAGE_BYTES: u64 = 64 * 1024 * 1024;

/// Maximum image file size accepted for Save Copy (256 MiB).
const MAX_SAVE_IMAGE_BYTES: u64 = 256 * 1024 * 1024;

/// Maximum decoded fallback PNG byte size sent over IPC (32 MiB).
const MAX_FALLBACK_PNG_BYTES: usize = 32 * 1024 * 1024;

/// Maximum decoded RGBA8 pixel buffer size (128 MiB, ~33 MP at 4 B/px) to guard against PNG bombs.
#[cfg(any(
    target_os = "macos",
    target_os = "windows",
    all(test, not(any(target_os = "android", target_os = "ios")))
))]
const MAX_DECODED_RGBA_BYTES: usize = 128 * 1024 * 1024;

const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// Result of `vault_copy_image`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultImageCopyResult {
    pub ok: bool,
    pub status: String,
    pub path: String,
    #[serde(default)]
    pub needs_fallback_png: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Result of `vault_share_image`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultImageShareResult {
    pub ok: bool,
    pub status: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Result of `vault_save_image_copy`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultImageSaveResult {
    pub ok: bool,
    pub cancelled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ResolvedVaultImage {
    canonical_file: PathBuf,
    rel_path: String,
    file_name: String,
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    mime: &'static str,
    #[cfg_attr(
        all(any(target_os = "android", target_os = "ios"), not(test)),
        allow(dead_code)
    )]
    extension: String,
}

/// Recognized notebook image extensions and their MIME types (mirrors `wasmVaultAssets.ts` and
/// `MediaShare.kt`).
pub(crate) fn image_mime_for_extension(ext: &str) -> Option<&'static str> {
    match ext.to_ascii_lowercase().as_str() {
        "png" => Some("image/png"),
        "apng" => Some("image/apng"),
        "jpg" | "jpeg" | "jfif" | "pjpeg" | "pjp" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "svg" => Some("image/svg+xml"),
        "avif" => Some("image/avif"),
        "bmp" => Some("image/bmp"),
        "ico" | "cur" => Some("image/x-icon"),
        "tif" | "tiff" => Some("image/tiff"),
        "heic" => Some("image/heic"),
        "heif" => Some("image/heif"),
        "jxl" => Some("image/jxl"),
        _ => None,
    }
}

fn percent_decode_path(raw: &str) -> Option<String> {
    if !raw.contains('%') {
        return None;
    }
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hi = (bytes[i + 1] as char).to_digit(16)?;
            let lo = (bytes[i + 2] as char).to_digit(16)?;
            out.push(((hi << 4) | lo) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    let decoded = String::from_utf8(out).ok()?;
    (decoded != raw).then_some(decoded)
}

fn clean_rel_candidate(raw: &str) -> String {
    raw.trim()
        .replace('\\', "/")
        .trim_start_matches("./")
        .trim_start_matches('/')
        .to_owned()
}

fn active_vault_context<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<(String, Option<String>), String> {
    let state = app
        .try_state::<Mutex<AppBackend>>()
        .ok_or_else(|| "Backend state is not initialized".to_owned())?;
    let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
    let root = backend
        .active_vault_path()
        .map(str::to_owned)
        .ok_or_else(|| "No active notebook is open".to_owned())?;
    let attachments_folder = backend
        .dispatch("vault.config.get", serde_json::json!({}))
        .ok()
        .and_then(|val| {
            val.get("attachmentsFolder")
                .and_then(serde_json::Value::as_str)
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
        });
    Ok((root, attachments_folder))
}

fn try_resolve_vault_image_exact(
    root_norm: &str,
    canonical_root: &Path,
    rel_candidate: &str,
    max_bytes: u64,
) -> Result<ResolvedVaultImage, String> {
    if rel_candidate.contains('\0') {
        return Err("EINVAL: path must not contain NUL bytes".to_owned());
    }
    let resolved = resolve_entry(root_norm, rel_candidate)?;
    if is_hidden_path(&resolved.rel) {
        return Err(format!(
            "EINVAL: hidden notebook paths cannot be exported: {}",
            resolved.rel
        ));
    }
    let canonical_file = fs::canonicalize(&resolved.abs).map_err(|e| io_err(&e, &resolved.rel))?;
    if !canonical_file.starts_with(canonical_root) {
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
    if meta.len() > max_bytes {
        return Err(format!(
            "EFBIG: image exceeds maximum allowed size ({} bytes): {}",
            max_bytes, resolved.rel
        ));
    }
    let ext = canonical_file
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let mime = image_mime_for_extension(&ext).ok_or_else(|| {
        format!(
            "EINVAL: file is not a supported image format: {}",
            resolved.rel
        )
    })?;
    let file_name = canonical_file
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty())
        .unwrap_or("image")
        .to_owned();
    Ok(ResolvedVaultImage {
        canonical_file,
        rel_path: resolved.rel,
        file_name,
        mime,
        extension: ext,
    })
}

/// Resolves `rel_path` inside `vault_root`, verifying lexical safety, canonical containment,
/// non-hidden status, file size cap, and supported image extension. Also retries percent-decoded
/// paths and bare filenames under the vault's attachments folder / `assets/`.
fn resolve_vault_image(
    vault_root: &str,
    rel_path: &str,
    attachments_folder: Option<&str>,
    max_bytes: u64,
) -> Result<ResolvedVaultImage, String> {
    let raw = rel_path.trim();
    if raw.is_empty() {
        return Err("EINVAL: image path must not be empty".to_owned());
    }
    if raw.contains('\0') {
        return Err("EINVAL: path must not contain NUL bytes".to_owned());
    }
    if Path::new(raw).is_absolute() || raw.starts_with('/') || raw.starts_with('\\') {
        return Err(format!(
            "EINVAL: absolute paths are not allowed (expected vault-relative path): {raw}"
        ));
    }

    let root_path = validate_root(vault_root)?;
    let root_norm = normalize_root_str(&root_path.to_string_lossy());
    let canonical_root = fs::canonicalize(&root_path).map_err(|e| io_err(&e, vault_root))?;

    let mut candidates: Vec<String> = Vec::new();
    let cleaned = clean_rel_candidate(raw);
    if !cleaned.is_empty() {
        candidates.push(cleaned.clone());
    }
    if let Some(decoded) = percent_decode_path(raw) {
        if decoded.contains('\0') {
            return Err("EINVAL: path must not contain NUL bytes".to_owned());
        }
        let decoded_trimmed = decoded.trim();
        if Path::new(decoded_trimmed).is_absolute()
            || decoded_trimmed.starts_with('/')
            || decoded_trimmed.starts_with('\\')
        {
            return Err(format!(
                "EINVAL: absolute paths are not allowed (expected vault-relative path): {raw}"
            ));
        }
        let cleaned_decoded = clean_rel_candidate(&decoded);
        if !cleaned_decoded.is_empty() && !candidates.contains(&cleaned_decoded) {
            candidates.push(cleaned_decoded);
        }
    }

    // Bare filenames (e.g. `![[kot.png]]` before attachment index hydration) may live inside the
    // configured attachments folder or default `assets/`.
    let base_candidates = candidates.clone();
    for base in base_candidates {
        if !base.contains('/') {
            if let Some(folder) = attachments_folder {
                let f = clean_rel_candidate(folder);
                if !f.is_empty() {
                    let joined = format!("{f}/{base}");
                    if !candidates.contains(&joined) {
                        candidates.push(joined);
                    }
                }
            }
            let default_assets = format!("assets/{base}");
            if !candidates.contains(&default_assets) {
                candidates.push(default_assets);
            }
        }
    }

    let mut first_err: Option<String> = None;
    for candidate in &candidates {
        match try_resolve_vault_image_exact(&root_norm, &canonical_root, candidate, max_bytes) {
            Ok(resolved) => return Ok(resolved),
            Err(err) => {
                let is_not_found = err.starts_with("ENOENT:");
                if first_err.is_none() {
                    first_err = Some(err.clone());
                }
                // Any security, format, or size violation (traversal, hidden path, symlink escape,
                // directory, non-image, EFBIG) stops immediately rather than being masked by ENOENT.
                if !is_not_found {
                    return Err(err);
                }
            }
        }
    }

    Err(first_err.unwrap_or_else(|| format!("ENOENT: image not found: {raw}")))
}

fn decode_fallback_png(raw: &str) -> Result<Vec<u8>, String> {
    let trimmed = raw.trim();
    let b64 = trimmed
        .strip_prefix("data:image/png;base64,")
        .or_else(|| trimmed.strip_prefix("data:IMAGE/PNG;base64,"))
        .unwrap_or(trimmed);
    if b64.is_empty() {
        return Err("EINVAL: fallback PNG payload is empty".to_owned());
    }
    // Base64 expands 3 bytes into 4 chars; check rough upper bound before decoding.
    if b64.len() > (MAX_FALLBACK_PNG_BYTES / 3 + 2) * 4 {
        return Err("EFBIG: fallback PNG exceeds maximum size".to_owned());
    }
    let bytes = base64::decode_strict(b64.as_bytes())
        .ok_or_else(|| "EINVAL: fallback PNG is not valid base64".to_owned())?;
    if bytes.len() > MAX_FALLBACK_PNG_BYTES {
        return Err("EFBIG: fallback PNG exceeds maximum size".to_owned());
    }
    if !bytes.starts_with(PNG_MAGIC) {
        return Err("EINVAL: fallback payload does not have a valid PNG header".to_owned());
    }
    Ok(bytes)
}

#[cfg(any(
    target_os = "macos",
    target_os = "windows",
    all(test, not(any(target_os = "android", target_os = "ios")))
))]
#[derive(Debug, Clone, PartialEq, Eq)]
struct DecodedRgba {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

/// Decodes a PNG byte stream into tightly packed 8-bit RGBA pixels with a strict memory cap.
#[cfg(any(
    target_os = "macos",
    target_os = "windows",
    all(test, not(any(target_os = "android", target_os = "ios")))
))]
fn decode_png_to_rgba(png_bytes: &[u8]) -> Result<DecodedRgba, String> {
    if !png_bytes.starts_with(PNG_MAGIC) {
        return Err("EINVAL: input is not a PNG image".to_owned());
    }
    let limits = png::Limits {
        bytes: MAX_DECODED_RGBA_BYTES,
    };
    let mut decoder = png::Decoder::new_with_limits(std::io::Cursor::new(png_bytes), limits);
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| match e {
        png::DecodingError::LimitsExceeded => {
            "EFBIG: PNG header exceeds decoder memory limits".to_owned()
        }
        other => format!("EINVAL: could not decode PNG header: {other}"),
    })?;
    let header_width = reader.info().width as usize;
    let header_height = reader.info().height as usize;
    let header_pixels = header_width
        .checked_mul(header_height)
        .ok_or_else(|| "EFBIG: PNG pixel count overflow".to_owned())?;
    let header_rgba_len = header_pixels
        .checked_mul(4)
        .ok_or_else(|| "EFBIG: PNG RGBA size overflow".to_owned())?;
    if header_rgba_len > MAX_DECODED_RGBA_BYTES {
        return Err("EFBIG: decoded PNG RGBA buffer exceeds limit".to_owned());
    }
    let buf_size = reader
        .output_buffer_size()
        .ok_or_else(|| "EFBIG: PNG dimensions overflow buffer size".to_owned())?;
    if buf_size > MAX_DECODED_RGBA_BYTES {
        return Err("EFBIG: decoded PNG exceeds memory limit".to_owned());
    }
    let mut buf = vec![0u8; buf_size];
    let info = reader.next_frame(&mut buf).map_err(|e| match e {
        png::DecodingError::LimitsExceeded => {
            "EFBIG: PNG frame exceeds decoder memory limits".to_owned()
        }
        other => format!("EINVAL: could not decode PNG frame: {other}"),
    })?;
    let width = info.width as usize;
    let height = info.height as usize;
    let pixels = width
        .checked_mul(height)
        .ok_or_else(|| "EFBIG: PNG pixel count overflow".to_owned())?;
    let rgba_len = pixels
        .checked_mul(4)
        .ok_or_else(|| "EFBIG: PNG RGBA size overflow".to_owned())?;
    if rgba_len > MAX_DECODED_RGBA_BYTES {
        return Err("EFBIG: decoded PNG RGBA buffer exceeds limit".to_owned());
    }
    let src = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => src.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity(rgba_len);
            for &[r, g, b] in src.as_chunks::<3>().0 {
                out.extend_from_slice(&[r, g, b, 255]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity(rgba_len);
            for &g in src {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity(rgba_len);
            for &[g, a] in src.as_chunks::<2>().0 {
                out.extend_from_slice(&[g, g, g, a]);
            }
            out
        }
        png::ColorType::Indexed => {
            return Err("EINVAL: indexed PNG was not expanded by decoder".to_owned());
        }
    };
    if rgba.len() != rgba_len {
        return Err("EINVAL: decoded PNG frame size mismatch".to_owned());
    }
    Ok(DecodedRgba {
        width,
        height,
        rgba,
    })
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
static SAVE_TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Streams a source image file to `dest` losslessly via a unique atomic temp file without loading
/// the entire image into RAM and without truncating the source when both paths refer to the same file.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn copy_file_safely(canonical_src: &Path, dest: &Path) -> Result<PathBuf, String> {
    use std::io::{self, Write};
    use std::sync::atomic::Ordering;

    if let Ok(canonical_dest) = fs::canonicalize(dest)
        && canonical_dest == canonical_src
    {
        return Ok(canonical_dest);
    }
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| format!("EINVAL: invalid destination path: {}", dest.display()))?;
    fs::create_dir_all(parent).map_err(|e| io_err(&e, &parent.to_string_lossy()))?;

    let mut src_file =
        fs::File::open(canonical_src).map_err(|e| io_err(&e, &canonical_src.to_string_lossy()))?;

    let pid = std::process::id();
    let (tmp, mut tmp_file) = (|| -> io::Result<(PathBuf, fs::File)> {
        for _ in 0..32 {
            let seq = SAVE_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let candidate = parent.join(format!(".brulion-save-{pid}-{seq}-{nanos}.tmp"));
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&candidate)
            {
                Ok(file) => return Ok((candidate, file)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "could not allocate a temporary file name",
        ))
    })()
    .map_err(|e| io_err(&e, &dest.to_string_lossy()))?;

    let write_res = (|| -> io::Result<()> {
        io::copy(&mut src_file, &mut tmp_file)?;
        tmp_file.flush()?;
        tmp_file.sync_all()?;
        Ok(())
    })();
    drop(tmp_file);
    drop(src_file);
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(io_err(&e, &dest.to_string_lossy()));
    }
    if let Err(rename_err) = fs::rename(&tmp, dest) {
        // Fallback when target cannot be atomically replaced directly (e.g. some Windows FSes).
        if let Err(copy_err) = fs::copy(&tmp, dest) {
            let _ = fs::remove_file(&tmp);
            return Err(format!(
                "EIO: could not save image copy to {}: {rename_err}; {copy_err}",
                dest.display()
            ));
        }
        let _ = fs::remove_file(&tmp);
    }
    Ok(dest.to_path_buf())
}

#[cfg(target_os = "linux")]
enum LinuxCopyOutcome {
    Copied,
    NeedsFallbackPng(String),
}

#[cfg(target_os = "linux")]
fn copy_image_linux<R: Runtime>(
    app: &AppHandle<R>,
    canonical_file: PathBuf,
    fallback_png: Option<Vec<u8>>,
) -> Result<LinuxCopyOutcome, String> {
    use std::sync::mpsc;
    use std::time::Duration;

    use gtk::gdk_pixbuf::prelude::PixbufLoaderExt;
    use gtk::gdk_pixbuf::{Pixbuf, PixbufLoader};

    let (tx, rx) = mpsc::channel();
    app.run_on_main_thread(move || {
        let res = (|| -> Result<LinuxCopyOutcome, String> {
            let pixbuf = match Pixbuf::from_file(&canonical_file) {
                Ok(pb) => pb.apply_embedded_orientation().unwrap_or(pb),
                Err(file_err) => {
                    let Some(png_bytes) = fallback_png else {
                        return Ok(LinuxCopyOutcome::NeedsFallbackPng(file_err.to_string()));
                    };
                    let loader = PixbufLoader::with_type("png")
                        .map_err(|e| format!("gdk-pixbuf PNG loader failed: {e}"))?;
                    loader
                        .write(&png_bytes)
                        .map_err(|e| format!("gdk-pixbuf PNG write failed: {e}"))?;
                    loader
                        .close()
                        .map_err(|e| format!("gdk-pixbuf PNG close failed: {e}"))?;
                    loader.pixbuf().ok_or_else(|| {
                        "gdk-pixbuf produced no image from fallback PNG".to_owned()
                    })?
                }
            };
            let clipboard = gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD);
            clipboard.set_image(&pixbuf);
            clipboard.store();
            Ok(LinuxCopyOutcome::Copied)
        })();
        let _ = tx.send(res);
    })
    .map_err(|e| format!("the main thread cannot be reached: {e}"))?;

    rx.recv_timeout(Duration::from_secs(10))
        .map_err(|_| "the clipboard did not answer in time".to_owned())?
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
enum DesktopArboardOutcome {
    Copied,
    NeedsFallbackPng,
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn copy_image_arboard(
    canonical_file: &Path,
    extension: &str,
    fallback_png: Option<Vec<u8>>,
) -> Result<DesktopArboardOutcome, String> {
    let decoded = if let Some(png_bytes) = fallback_png {
        decode_png_to_rgba(&png_bytes)?
    } else if extension == "png" {
        let disk_bytes =
            fs::read(canonical_file).map_err(|e| io_err(&e, &canonical_file.to_string_lossy()))?;
        decode_png_to_rgba(&disk_bytes)?
    } else {
        return Ok(DesktopArboardOutcome::NeedsFallbackPng);
    };

    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    let image = arboard::ImageData {
        width: decoded.width,
        height: decoded.height,
        bytes: std::borrow::Cow::Owned(decoded.rgba),
    };
    clipboard.set_image(image).map_err(|e| e.to_string())?;
    Ok(DesktopArboardOutcome::Copied)
}

/// Copies a notebook image to the system clipboard (GTK3 pixbuf on Linux with EXIF orientation,
/// `arboard` on macOS/Windows, and `BrulionFileProvider` `ClipData` URI on Android).
#[tauri::command]
pub async fn vault_copy_image<R: Runtime>(
    app: AppHandle<R>,
    rel_path: String,
    fallback_png_base64: Option<String>,
) -> Result<VaultImageCopyResult, String> {
    crate::startup::wait_ready(&app).await?;
    let (vault_root, attachments_folder) = active_vault_context(&app)?;

    let fallback_png = match fallback_png_base64.as_deref() {
        Some(raw) if !raw.trim().is_empty() => Some(decode_fallback_png(raw)?),
        _ => None,
    };

    let resolved = tauri::async_runtime::spawn_blocking(move || {
        resolve_vault_image(
            &vault_root,
            &rel_path,
            attachments_folder.as_deref(),
            MAX_CLIPBOARD_IMAGE_BYTES,
        )
    })
    .await
    .map_err(|e| format!("EIO: image lookup task failed: {e}"))??;

    #[cfg(target_os = "linux")]
    {
        let rel = resolved.rel_path.clone();
        match copy_image_linux(&app, resolved.canonical_file, fallback_png)? {
            LinuxCopyOutcome::Copied => Ok(VaultImageCopyResult {
                ok: true,
                status: "copied".to_owned(),
                path: rel,
                needs_fallback_png: false,
                error: None,
            }),
            LinuxCopyOutcome::NeedsFallbackPng(reason) => Ok(VaultImageCopyResult {
                ok: false,
                status: "needs_fallback_png".to_owned(),
                path: rel,
                needs_fallback_png: true,
                error: Some(reason),
            }),
        }
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let rel = resolved.rel_path.clone();
        let canonical = resolved.canonical_file;
        let ext = resolved.extension;
        let outcome = tauri::async_runtime::spawn_blocking(move || {
            copy_image_arboard(&canonical, &ext, fallback_png)
        })
        .await
        .map_err(|e| format!("EIO: clipboard task failed: {e}"))??;
        match outcome {
            DesktopArboardOutcome::Copied => Ok(VaultImageCopyResult {
                ok: true,
                status: "copied".to_owned(),
                path: rel,
                needs_fallback_png: false,
                error: None,
            }),
            DesktopArboardOutcome::NeedsFallbackPng => Ok(VaultImageCopyResult {
                ok: false,
                status: "needs_fallback_png".to_owned(),
                path: rel,
                needs_fallback_png: true,
                error: None,
            }),
        }
    }

    #[cfg(target_os = "android")]
    {
        let _ = fallback_png;
        let abs = resolved.canonical_file.to_string_lossy().into_owned();
        let res = tauri_plugin_brulion_android::copy_image_clipboard(
            &app,
            tauri_plugin_brulion_android::CopyImageClipboardArgs {
                path: abs,
                mime: Some(resolved.mime.to_owned()),
                label: Some(resolved.file_name),
            },
        )
        .await?;
        Ok(VaultImageCopyResult {
            ok: res.ok,
            status: res.status,
            path: resolved.rel_path,
            needs_fallback_png: false,
            error: res.error,
        })
    }

    #[cfg(not(any(
        target_os = "linux",
        target_os = "macos",
        target_os = "windows",
        target_os = "android"
    )))]
    {
        let _ = fallback_png;
        Ok(VaultImageCopyResult {
            ok: false,
            status: "unsupported".to_owned(),
            path: resolved.rel_path,
            needs_fallback_png: false,
            error: Some("Image clipboard is not available on this platform".to_owned()),
        })
    }
}

/// Shares a notebook image via the Android native Sharesheet (`ACTION_SEND` + `BrulionFileProvider`).
/// Returns `status: "unsupported"` on desktop platforms.
#[tauri::command]
pub async fn vault_share_image<R: Runtime>(
    app: AppHandle<R>,
    rel_path: String,
    title: Option<String>,
    chooser_title: Option<String>,
) -> Result<VaultImageShareResult, String> {
    crate::startup::wait_ready(&app).await?;
    let (vault_root, attachments_folder) = active_vault_context(&app)?;

    let resolved = tauri::async_runtime::spawn_blocking(move || {
        resolve_vault_image(
            &vault_root,
            &rel_path,
            attachments_folder.as_deref(),
            MAX_SAVE_IMAGE_BYTES,
        )
    })
    .await
    .map_err(|e| format!("EIO: image lookup task failed: {e}"))??;

    #[cfg(target_os = "android")]
    {
        let abs = resolved.canonical_file.to_string_lossy().into_owned();
        let res = tauri_plugin_brulion_android::share_file(
            &app,
            tauri_plugin_brulion_android::ShareFileArgs {
                path: abs,
                mime: Some(resolved.mime.to_owned()),
                title: title.or(Some(resolved.file_name)),
                chooser_title,
            },
        )
        .await?;
        let ok = res.status == "started";
        Ok(VaultImageShareResult {
            ok,
            status: res.status,
            path: resolved.rel_path,
            error: None,
        })
    }

    #[cfg(not(target_os = "android"))]
    {
        let _ = (title, chooser_title);
        Ok(VaultImageShareResult {
            ok: false,
            status: "unsupported".to_owned(),
            path: resolved.rel_path,
            error: None,
        })
    }
}

/// Opens a native desktop Save As dialog and writes a lossless byte-for-byte copy of a notebook
/// image to the user's chosen destination.
#[tauri::command]
pub async fn vault_save_image_copy<R: Runtime>(
    app: AppHandle<R>,
    rel_path: String,
    dialog_title: Option<String>,
) -> Result<VaultImageSaveResult, String> {
    crate::startup::wait_ready(&app).await?;
    let (vault_root, attachments_folder) = active_vault_context(&app)?;

    let resolved = tauri::async_runtime::spawn_blocking(move || {
        resolve_vault_image(
            &vault_root,
            &rel_path,
            attachments_folder.as_deref(),
            MAX_SAVE_IMAGE_BYTES,
        )
    })
    .await
    .map_err(|e| format!("EIO: image lookup task failed: {e}"))??;

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        use tauri_plugin_dialog::DialogExt;

        let app_clone = app.clone();
        let file_name = resolved.file_name.clone();
        let ext = resolved.extension.clone();
        let picked = tauri::async_runtime::spawn_blocking(move || {
            let mut builder = app_clone.dialog().file().set_file_name(&file_name);
            if let Some(title) = dialog_title
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                builder = builder.set_title(title);
            }
            if !ext.is_empty() {
                builder = builder.add_filter(ext.to_ascii_uppercase(), &[ext.as_str()]);
            }
            builder.blocking_save_file()
        })
        .await
        .map_err(|e| format!("EIO: save dialog task failed: {e}"))?;

        let Some(file_path) = picked else {
            return Ok(VaultImageSaveResult {
                ok: false,
                cancelled: true,
                saved_path: None,
                error: None,
            });
        };
        let dest = file_path
            .into_path()
            .map_err(|e| format!("EINVAL: unsupported save destination: {e}"))?;
        let canonical_src = resolved.canonical_file;
        let saved =
            tauri::async_runtime::spawn_blocking(move || copy_file_safely(&canonical_src, &dest))
                .await
                .map_err(|e| format!("EIO: file copy task failed: {e}"))??;
        Ok(VaultImageSaveResult {
            ok: true,
            cancelled: false,
            saved_path: Some(saved.to_string_lossy().into_owned()),
            error: None,
        })
    }

    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = (dialog_title, resolved);
        Ok(VaultImageSaveResult {
            ok: false,
            cancelled: false,
            saved_path: None,
            error: Some("Save As dialog is not available on mobile".to_owned()),
        })
    }
}

/// Reveals a notebook image in the desktop OS file manager (`reveal_item_in_dir`).
#[tauri::command]
pub async fn vault_reveal_image<R: Runtime>(
    app: AppHandle<R>,
    rel_path: String,
) -> Result<bool, String> {
    crate::startup::wait_ready(&app).await?;
    let (vault_root, attachments_folder) = active_vault_context(&app)?;

    let resolved = tauri::async_runtime::spawn_blocking(move || {
        resolve_vault_image(
            &vault_root,
            &rel_path,
            attachments_folder.as_deref(),
            MAX_SAVE_IMAGE_BYTES,
        )
    })
    .await
    .map_err(|e| format!("EIO: image lookup task failed: {e}"))??;

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        use tauri_plugin_opener::OpenerExt;

        app.opener()
            .reveal_item_in_dir(&resolved.canonical_file)
            .map_err(|e| format!("Could not reveal image in folder: {e}"))?;
        Ok(true)
    }

    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = resolved;
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    /// Valid 1x1 RGBA PNG for cross-platform path and fallback-header tests (no `png` crate on Android).
    const SAMPLE_1X1_PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8,
        0xCF, 0xC0, 0xF0, 0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99, 0x3D, 0x1D, 0x00, 0x00,
        0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    fn tiny_png(color_type: png::ColorType, bit_depth: png::BitDepth, raw_data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, 2, 1);
            encoder.set_color(color_type);
            encoder.set_depth(bit_depth);
            if color_type == png::ColorType::Indexed {
                encoder.set_palette(vec![255, 0, 0, 0, 255, 0]);
            }
            let mut writer = encoder.write_header().expect("png header");
            writer.write_image_data(raw_data).expect("png data");
        }
        out
    }

    #[test]
    fn resolves_polish_and_percent_encoded_vault_images_and_bare_names() {
        let dir = tempdir().expect("tempdir");
        let root = dir.path();
        let assets = root.join("Załączniki");
        fs::create_dir_all(&assets).expect("mkdir");
        let img = assets.join("zdjęcie żółwia.png");
        fs::write(&img, SAMPLE_1X1_PNG).expect("write png");

        let root_str = root.to_string_lossy();
        let exact = resolve_vault_image(
            &root_str,
            "Załączniki/zdjęcie żółwia.png",
            Some("Załączniki"),
            MAX_CLIPBOARD_IMAGE_BYTES,
        )
        .expect("exact polish path");
        assert_eq!(exact.mime, "image/png");
        assert_eq!(exact.file_name, "zdjęcie żółwia.png");

        let encoded = resolve_vault_image(
            &root_str,
            "Za%C5%82%C4%85czniki/zdj%C4%99cie%20%C5%BC%C3%B3%C5%82wia.png",
            Some("Załączniki"),
            MAX_CLIPBOARD_IMAGE_BYTES,
        )
        .expect("percent-encoded polish path");
        assert_eq!(encoded.canonical_file, exact.canonical_file);

        let bare = resolve_vault_image(
            &root_str,
            "zdjęcie żółwia.png",
            Some("Załączniki"),
            MAX_CLIPBOARD_IMAGE_BYTES,
        )
        .expect("bare filename resolved in configured attachments folder");
        assert_eq!(bare.canonical_file, exact.canonical_file);
    }

    #[test]
    fn rejects_traversal_absolute_hidden_symlink_and_non_image_paths() {
        let dir = tempdir().expect("tempdir");
        let vault = dir.path().join("vault");
        let outside = dir.path().join("outside");
        fs::create_dir_all(vault.join("assets")).expect("mkdir assets");
        fs::create_dir_all(vault.join(".brulion")).expect("mkdir .brulion");
        fs::create_dir_all(&outside).expect("mkdir outside");

        let secret_note = vault.join("Notatka.md");
        fs::write(&secret_note, "tajne").expect("write note");
        let hidden_img = vault.join(".brulion/cache.png");
        fs::write(&hidden_img, SAMPLE_1X1_PNG).expect("write hidden png");
        let outside_img = outside.join("obcy.png");
        fs::write(&outside_img, SAMPLE_1X1_PNG).expect("write outside png");

        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside_img, vault.join("assets/escape.png"))
            .expect("create symlink");

        let root_str = vault.to_string_lossy();
        assert!(resolve_vault_image(&root_str, "", None, MAX_CLIPBOARD_IMAGE_BYTES).is_err());
        assert!(
            resolve_vault_image(
                &root_str,
                "../outside/obcy.png",
                None,
                MAX_CLIPBOARD_IMAGE_BYTES
            )
            .is_err()
        );
        assert!(
            resolve_vault_image(
                &root_str,
                &outside_img.to_string_lossy(),
                None,
                MAX_CLIPBOARD_IMAGE_BYTES
            )
            .is_err()
        );
        assert!(
            resolve_vault_image(
                &root_str,
                ".brulion/cache.png",
                None,
                MAX_CLIPBOARD_IMAGE_BYTES
            )
            .is_err()
        );
        assert!(
            resolve_vault_image(&root_str, "Notatka.md", None, MAX_CLIPBOARD_IMAGE_BYTES).is_err()
        );
        assert!(
            resolve_vault_image(
                &root_str,
                "assets/a\0b.png",
                None,
                MAX_CLIPBOARD_IMAGE_BYTES
            )
            .is_err()
        );
        #[cfg(unix)]
        assert!(
            resolve_vault_image(
                &root_str,
                "assets/escape.png",
                None,
                MAX_CLIPBOARD_IMAGE_BYTES
            )
            .is_err()
        );
    }

    #[test]
    fn fallback_png_validation_rejects_bad_base64_and_non_png() {
        let b64 = base64::encode(SAMPLE_1X1_PNG);
        assert_eq!(decode_fallback_png(&b64).expect("raw b64"), SAMPLE_1X1_PNG);
        assert_eq!(
            decode_fallback_png(&format!("data:image/png;base64,{b64}")).expect("data url"),
            SAMPLE_1X1_PNG
        );
        assert!(decode_fallback_png("").is_err());
        assert!(decode_fallback_png("not!valid!base64").is_err());
        assert!(decode_fallback_png(&base64::encode(b"not a png")).is_err());
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    #[test]
    fn decodes_all_png_color_types_to_rgba8_and_copies_file_safely() {
        let rgba_png = tiny_png(
            png::ColorType::Rgba,
            png::BitDepth::Eight,
            &[1, 2, 3, 4, 5, 6, 7, 8],
        );
        assert_eq!(
            decode_png_to_rgba(&rgba_png).expect("rgba"),
            DecodedRgba {
                width: 2,
                height: 1,
                rgba: vec![1, 2, 3, 4, 5, 6, 7, 8],
            }
        );

        let rgb_png = tiny_png(
            png::ColorType::Rgb,
            png::BitDepth::Eight,
            &[10, 20, 30, 40, 50, 60],
        );
        assert_eq!(
            decode_png_to_rgba(&rgb_png).expect("rgb").rgba,
            vec![10, 20, 30, 255, 40, 50, 60, 255]
        );

        let gray_png = tiny_png(png::ColorType::Grayscale, png::BitDepth::Eight, &[11, 22]);
        assert_eq!(
            decode_png_to_rgba(&gray_png).expect("gray").rgba,
            vec![11, 11, 11, 255, 22, 22, 22, 255]
        );

        let gray_alpha_png = tiny_png(
            png::ColorType::GrayscaleAlpha,
            png::BitDepth::Eight,
            &[9, 100, 18, 200],
        );
        assert_eq!(
            decode_png_to_rgba(&gray_alpha_png)
                .expect("gray-alpha")
                .rgba,
            vec![9, 9, 9, 100, 18, 18, 18, 200]
        );

        let indexed_png = tiny_png(png::ColorType::Indexed, png::BitDepth::Eight, &[0, 1]);
        assert_eq!(
            decode_png_to_rgba(&indexed_png).expect("indexed").rgba,
            vec![255, 0, 0, 255, 0, 255, 0, 255]
        );

        assert!(decode_png_to_rgba(b"corrupt").is_err());

        // Safe lossless file copy + same-file no-op protection.
        let dir = tempdir().expect("tempdir");
        let src = dir.path().join("źródło.png");
        let dest = dir.path().join("kopia/kopia-żółw.png");
        fs::write(&src, &rgba_png).expect("write src");
        let canonical_src = fs::canonicalize(&src).expect("canonical src");

        let copied = copy_file_safely(&canonical_src, &dest).expect("copy to new dest");
        assert_eq!(fs::read(&copied).expect("read copied"), rgba_png);

        let same = copy_file_safely(&canonical_src, &src).expect("same file no-op");
        assert_eq!(same, canonical_src);
        assert_eq!(fs::read(&src).expect("src untouched"), rgba_png);
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    fn png_crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in bytes {
            crc ^= u32::from(b);
            for _ in 0..8 {
                if crc & 1 != 0 {
                    crc = (crc >> 1) ^ 0xEDB8_8320;
                } else {
                    crc >>= 1;
                }
            }
        }
        !crc
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    fn append_png_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(chunk_type);
        out.extend_from_slice(data);
        let crc = png_crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }

    /// Builds a minimal valid-CRC PNG header claiming arbitrary dimensions + a stub IDAT chunk
    /// so `png::Decoder::read_info()` returns the header without allocating full pixel data.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    fn build_png_header_bomb(width: u32, height: u32, color_type: u8) -> Vec<u8> {
        let mut out = Vec::from(PNG_MAGIC.as_slice());
        let mut ihdr = Vec::with_capacity(13);
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.push(8); // bit depth
        ihdr.push(color_type);
        ihdr.push(0); // compression
        ihdr.push(0); // filter
        ihdr.push(0); // interlace
        append_png_chunk(&mut out, b"IHDR", &ihdr);
        append_png_chunk(&mut out, b"IDAT", &[0x78]);
        append_png_chunk(&mut out, b"IEND", &[]);
        out
    }

    #[test]
    fn enforces_oom_and_size_caps_with_efbig() {
        let dir = tempdir().expect("tempdir");
        let vault = dir.path().join("vault");
        let assets = vault.join("assets");
        fs::create_dir_all(&assets).expect("mkdir assets");

        // Exact small size cap boundary on Polish filename.
        let small = assets.join("zdjęcie-żółć.png");
        fs::write(&small, SAMPLE_1X1_PNG).expect("write small png");
        let exact_len = SAMPLE_1X1_PNG.len() as u64;
        let root_str = vault.to_string_lossy();
        assert!(resolve_vault_image(&root_str, "assets/zdjęcie-żółć.png", None, exact_len).is_ok());
        let too_big_small =
            resolve_vault_image(&root_str, "assets/zdjęcie-żółć.png", None, exact_len - 1)
                .expect_err("must reject image larger than cap");
        assert!(
            too_big_small.starts_with("EFBIG:"),
            "expected EFBIG for capped file, got: {too_big_small}"
        );

        // Real MAX_CLIPBOARD_IMAGE_BYTES cap verified via a zero-block sparse file.
        let oversized = assets.join("ogromne-zdjęcie-żółć.png");
        let sparse = fs::File::create(&oversized).expect("create sparse file");
        sparse
            .set_len(MAX_CLIPBOARD_IMAGE_BYTES + 1)
            .expect("set sparse length");
        drop(sparse);
        let over_clip = resolve_vault_image(
            &root_str,
            "assets/ogromne-zdjęcie-żółć.png",
            None,
            MAX_CLIPBOARD_IMAGE_BYTES,
        )
        .expect_err("must reject image exceeding MAX_CLIPBOARD_IMAGE_BYTES");
        assert!(
            over_clip.starts_with("EFBIG:"),
            "expected EFBIG for > MAX_CLIPBOARD_IMAGE_BYTES, got: {over_clip}"
        );

        // Fallback PNG pre-decode base64 upper-bound rejection (MAX_FALLBACK_PNG_BYTES).
        let pre_decode_over = "A".repeat((MAX_FALLBACK_PNG_BYTES / 3 + 2) * 4 + 4);
        let err_pre =
            decode_fallback_png(&pre_decode_over).expect_err("must reject huge base64 pre-decode");
        assert!(
            err_pre.starts_with("EFBIG:"),
            "expected EFBIG pre-decode, got: {err_pre}"
        );

        // Fallback PNG decoded-byte-length rejection right above MAX_FALLBACK_PNG_BYTES
        // (passes the rough base64 character check, then caught by exact decoded byte cap).
        let exact_post_decode_over = "A".repeat((MAX_FALLBACK_PNG_BYTES / 3 + 2) * 4);
        let err_post = decode_fallback_png(&exact_post_decode_over)
            .expect_err("must reject decoded fallback PNG > MAX_FALLBACK_PNG_BYTES");
        assert!(
            err_post.starts_with("EFBIG:"),
            "expected EFBIG post-decode, got: {err_post}"
        );

        // Uppercase data URL prefix also works cleanly.
        let b64 = base64::encode(SAMPLE_1X1_PNG);
        assert_eq!(
            decode_fallback_png(&format!("data:IMAGE/PNG;base64,{b64}")).expect("uppercase url"),
            SAMPLE_1X1_PNG
        );
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    #[test]
    fn rejects_png_dimension_bombs_before_decoding_pixels() {
        // 10_000 x 10_000 RGBA = 400 MiB > MAX_DECODED_RGBA_BYTES (128 MiB).
        let rgba_bomb = build_png_header_bomb(10_000, 10_000, 6);
        let err_rgba = decode_png_to_rgba(&rgba_bomb).expect_err("must reject 10k x 10k RGBA bomb");
        assert!(
            err_rgba.starts_with("EFBIG:"),
            "expected EFBIG for RGBA bomb, got: {err_rgba}"
        );

        // 6_000 x 6_000 Grayscale = 36 MiB raw gray (<= 128 MiB), but 144 MiB expanded RGBA (> 128 MiB).
        // Must be rejected with EFBIG before allocating or decompressing the frame.
        let gray_bomb = build_png_header_bomb(6_000, 6_000, 0);
        let err_gray =
            decode_png_to_rgba(&gray_bomb).expect_err("must reject 6k x 6k Grayscale RGBA bomb");
        assert!(
            err_gray.starts_with("EFBIG:"),
            "expected EFBIG for Grayscale RGBA bomb before frame decode, got: {err_gray}"
        );

        // Maximum spec dimensions (2^31 - 1 x 2^31 - 1) must reject with EFBIG, never overflow.
        let overflow_bomb = build_png_header_bomb(0x7FFF_FFFF, 0x7FFF_FFFF, 6);
        let err_overflow =
            decode_png_to_rgba(&overflow_bomb).expect_err("must reject dimension overflow bomb");
        assert!(
            err_overflow.starts_with("EFBIG:"),
            "expected EFBIG for dimension overflow bomb, got: {err_overflow}"
        );
    }

    #[test]
    fn percent_decode_path_rejects_malformed_sequences_and_bad_utf8() {
        assert_eq!(percent_decode_path("plain.png"), None);
        assert_eq!(percent_decode_path("%ZZ"), None);
        assert_eq!(percent_decode_path("assets/%ZZ.png"), None);
        assert_eq!(percent_decode_path("%2"), None);
        assert_eq!(percent_decode_path("foo%20bar%2"), None);
        assert_eq!(percent_decode_path("%FF%FE"), None);
        assert_eq!(
            percent_decode_path("zdj%C4%99cie-%C5%BC%C3%B3%C5%82%C4%87.png").as_deref(),
            Some("zdjęcie-żółć.png")
        );
        assert_eq!(
            percent_decode_path("%2e%2e/secret.png").as_deref(),
            Some("../secret.png")
        );
    }

    #[test]
    fn rejects_percent_encoded_backslash_traversal_directories_and_git_hidden_paths() {
        let dir = tempdir().expect("tempdir");
        let vault = dir.path().join("vault");
        let outside = dir.path().join("outside");
        fs::create_dir_all(vault.join("assets/katalog.png")).expect("mkdir dir named .png");
        fs::create_dir_all(vault.join("assets/podkatalog")).expect("mkdir subdir");
        fs::create_dir_all(vault.join(".brulion")).expect("mkdir .brulion");
        fs::create_dir_all(vault.join(".git")).expect("mkdir .git");
        fs::create_dir_all(&outside).expect("mkdir outside");

        fs::write(vault.join(".brulion/cache.png"), SAMPLE_1X1_PNG).expect("write .brulion png");
        fs::write(vault.join(".git/logo.png"), SAMPLE_1X1_PNG).expect("write .git png");
        fs::write(outside.join("secret.png"), SAMPLE_1X1_PNG).expect("write outside png");
        fs::write(vault.join("assets/zdjęcie-żółć.png"), SAMPLE_1X1_PNG)
            .expect("write valid polish png");

        let root_str = vault.to_string_lossy();

        // Legitimate Polish path succeeds.
        let ok = resolve_vault_image(
            &root_str,
            "assets/zdjęcie-żółć.png",
            None,
            MAX_CLIPBOARD_IMAGE_BYTES,
        )
        .expect("polish filename resolves");
        assert_eq!(ok.file_name, "zdjęcie-żółć.png");

        // Percent-encoded traversal & escapes must fail with EINVAL (not ENOENT).
        for bad in [
            "%2e%2e/outside/secret.png",
            "%2e%2e%2foutside%2fsecret.png",
            "%2e%2e%5coutside%5csecret.png",
            "%2fetc/passwd.png",
            "assets/%00evil.png",
            ".brulion%2fcache.png",
            ".git/logo.png",
            "..\\outside\\secret.png",
            "assets\\..\\..\\outside\\secret.png",
            "\\outside\\secret.png",
            "assets/katalog.png",
            "assets/podkatalog",
        ] {
            let err = resolve_vault_image(&root_str, bad, None, MAX_CLIPBOARD_IMAGE_BYTES)
                .expect_err(&format!("must reject {bad}"));
            assert!(
                err.starts_with("EINVAL:"),
                "expected EINVAL for {bad:?}, got: {err}"
            );
        }
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    #[test]
    fn decodes_16bit_png_and_streams_multi_chunk_copy_with_polish_names() {
        // 16-bit RGBA PNG (2x1): using XX*257 samples (`[b, b]` BE) yields exact `b` under STRIP_16.
        let rgba16_png = tiny_png(
            png::ColorType::Rgba,
            png::BitDepth::Sixteen,
            &[
                0x10, 0x10, 0x40, 0x40, 0x80, 0x80, 0xFF, 0xFF, 0xC0, 0xC0, 0x20, 0x20, 0x00, 0x00,
                0x80, 0x80,
            ],
        );
        assert_eq!(
            decode_png_to_rgba(&rgba16_png).expect("16-bit rgba"),
            DecodedRgba {
                width: 2,
                height: 1,
                rgba: vec![0x10, 0x40, 0x80, 0xFF, 0xC0, 0x20, 0x00, 0x80],
            }
        );

        // 16-bit Grayscale PNG (2x1) expands to RGBA8 with opaque alpha.
        let gray16_png = tiny_png(
            png::ColorType::Grayscale,
            png::BitDepth::Sixteen,
            &[0x20, 0x20, 0xE0, 0xE0],
        );
        assert_eq!(
            decode_png_to_rgba(&gray16_png).expect("16-bit gray"),
            DecodedRgba {
                width: 2,
                height: 1,
                rgba: vec![0x20, 0x20, 0x20, 0xFF, 0xE0, 0xE0, 0xE0, 0xFF],
            }
        );

        // Multi-chunk streaming copy (> 64 KiB) with Polish diacritics, overwrite, and zero temp leftovers.
        let dir = tempdir().expect("tempdir");
        let src = dir.path().join("zdjęcie-żółć-ąćęłńóśźż.png");
        let payload: Vec<u8> = (0..(256 * 1024usize)).map(|i| (i % 251) as u8).collect();
        fs::write(&src, &payload).expect("write multi-chunk src");
        let canonical_src = fs::canonicalize(&src).expect("canonical src");

        let dest_dir = dir.path().join("eksport-zażółć");
        let dest = dest_dir.join("kopia-zdjęcie-żółć-ąćęłńóśźż.png");
        let copied = copy_file_safely(&canonical_src, &dest).expect("streaming copy");
        assert_eq!(copied, dest);
        assert_eq!(fs::read(&dest).expect("read copied"), payload);

        // Overwrite existing file cleanly and leave no `.brulion-save-*` temp files behind.
        let updated: Vec<u8> = (0..(192 * 1024usize))
            .map(|i| ((i * 7 + 3) % 251) as u8)
            .collect();
        fs::write(&src, &updated).expect("rewrite src");
        let overwritten = copy_file_safely(&canonical_src, &dest).expect("streaming overwrite");
        assert_eq!(overwritten, dest);
        assert_eq!(fs::read(&dest).expect("read overwritten"), updated);

        let leftovers: Vec<String> = fs::read_dir(&dest_dir)
            .expect("read dest_dir")
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(".brulion-save-"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "expected no temp files left behind, found: {leftovers:?}"
        );
    }
}
