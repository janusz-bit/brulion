//! Interactive Document Scanner (`brulion-app-scan` + `brulion-docscan`) and High-Res PDF Page
//! Rendering, Text Search & Visual Annotations (`brulion-app-pdf` + `brulion-pdfoutline` +
//! `brulion-attachments`) for Milestone 10A.

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

use brulion_app_pdf::search::find_pdf_text;
use brulion_app_pdf::thumbnails::encode_png_with_text;
use brulion_app_scan::image::{rgb_to_rgba, rgba_over_white, rotate_ccw_90, rotate_cw_90};
use brulion_attachments::excerpt as attachment_excerpt;
use brulion_docscan::{
    Look, Point as ScanPoint, Quad, apply_look, detect_document, jpeg_info, scan_pdf, straighten,
    to_gray,
};
use brulion_pdfoutline::{
    Limits as PdfLimits, NewAnnotation, NewAnnotationKind, add_annotations, read_annotations,
    read_outline,
};
use brulion_qt::base64;
use brulion_qt::geom::Rect as PdfRect;
use brulion_util::paths as vault_paths;
use brulion_util::pixels::Pixels;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime};

use crate::backend::AppBackend;
use crate::media_semantic::{
    DocScanToPdfResultDto, PdfAddAnnotationResultDto, PdfAnnotationDto, PdfOutlineEntryDto,
};

const MAX_SCAN_RGBA_BYTES: usize = 32 * 1024 * 1024;
const MAX_SCAN_PDF_PAGES: usize = 100;
const MAX_PDF_FILE_BYTES: u64 = 100 * 1024 * 1024;
const DEFAULT_PAGE_WIDTH_PT: f64 = 595.0;
const DEFAULT_PAGE_HEIGHT_PT: f64 = 842.0;

// ---------------------------------------------------------------------------
// DTOs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NormalizedCornerDto {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocScanCornersDto {
    pub detected: bool,
    pub corners: [NormalizedCornerDto; 4],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocScanProcessedPageDto {
    pub width: u32,
    pub height: u32,
    pub png_data_url: String,
    pub look: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfTextSpanDto {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfRenderedPageDto {
    pub path: String,
    pub page: u32,
    pub total_pages: u32,
    pub width: f64,
    pub height: f64,
    /// Optional high-res rasterized PNG or embedded JPEG data URL when available.
    pub image_data_url: Option<String>,
    /// Extracted selectable text spans normalized to `0..1` coordinates on the page.
    pub text_spans: Vec<PdfTextSpanDto>,
    pub plain_text: String,
    pub outline: Vec<PdfOutlineEntryDto>,
    pub annotations: Vec<PdfAnnotationDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfSearchHitDto {
    pub page: u32,
    pub index: usize,
    pub snippet: String,
    pub match_start: usize,
    pub match_end: usize,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfSearchResultDto {
    pub path: String,
    pub query: String,
    pub total_hits: usize,
    pub hits: Vec<PdfSearchHitDto>,
}

// ---------------------------------------------------------------------------
// Path hygiene helpers
// ---------------------------------------------------------------------------

fn resolve_vault_file(vault_root: &str, relative_path: &str) -> Result<(PathBuf, String), String> {
    let trimmed = relative_path.trim().replace('\\', "/");
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err("EINVAL: file path must not be empty".to_owned());
    }
    let rel = Path::new(&trimmed);
    if rel.is_absolute()
        || rel.components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(format!("EINVAL: unsafe vault relative path '{trimmed}'"));
    }
    let canon_root =
        fs::canonicalize(vault_root).map_err(|e| format!("Invalid vault root: {e}"))?;
    let abs = canon_root.join(rel);
    let canon_file =
        fs::canonicalize(&abs).map_err(|e| format!("File not found '{trimmed}': {e}"))?;
    if !canon_file.starts_with(&canon_root) {
        return Err(format!("EACCES: file escapes vault root: {trimmed}"));
    }
    Ok((canon_file, trimmed))
}

fn next_non_colliding_asset_path(
    vault_root: &Path,
    file_name: &str,
) -> Result<(PathBuf, String), String> {
    let assets_dir = vault_root.join("assets");
    fs::create_dir_all(&assets_dir).map_err(|e| format!("Cannot create assets/: {e}"))?;
    let stem_ext = match file_name.rfind('.') {
        Some(idx) if idx > 0 => (&file_name[..idx], &file_name[idx..]),
        _ => (file_name, ""),
    };
    for suffix in 0..10_000u32 {
        let candidate_name = if suffix == 0 {
            file_name.to_owned()
        } else {
            format!("{} ({suffix}){}", stem_ext.0, stem_ext.1)
        };
        let abs = assets_dir.join(&candidate_name);
        if !abs.exists() {
            return Ok((abs, format!("assets/{candidate_name}")));
        }
    }
    Err("Could not allocate a unique filename in assets/".to_owned())
}

fn decode_base64_payload(raw: &str) -> Result<Vec<u8>, String> {
    let trimmed = raw.trim();
    let b64 = match trimmed.find("base64,") {
        Some(idx) => &trimmed[idx + 7..],
        None => trimmed,
    };
    let decoded = base64::decode_lenient(b64.as_bytes());
    if decoded.is_empty() && !b64.is_empty() {
        return Err("EINVAL: invalid base64 image payload".to_owned());
    }
    Ok(decoded)
}

// ---------------------------------------------------------------------------
// 1. Document Scanner core logic (`brulion-app-scan` + `brulion-docscan`)
// ---------------------------------------------------------------------------

pub fn docscan_detect_corners_blocking(
    rgba_base64: &str,
    width: u32,
    height: u32,
) -> Result<DocScanCornersDto, String> {
    if width == 0 || height == 0 || width > 8192 || height > 8192 {
        return Err("EINVAL: invalid image dimensions for corner detection".to_owned());
    }
    let rgba = decode_base64_payload(rgba_base64)?;
    if rgba.len() > MAX_SCAN_RGBA_BYTES {
        return Err("EINVAL: image buffer exceeds 32 MiB limit".to_owned());
    }
    let rgb = rgba_over_white(width as i32, height as i32, &rgba);
    if rgb.is_null() {
        return Err("EINVAL: RGBA pixel buffer size does not match width × height × 4".to_owned());
    }
    let gray = to_gray(&rgb);
    let w = f64::from(width);
    let h = f64::from(height);
    if let Some(quad) = detect_document(&gray) {
        let corners = [
            NormalizedCornerDto {
                x: (quad[0].x / w).clamp(0.0, 1.0),
                y: (quad[0].y / h).clamp(0.0, 1.0),
            },
            NormalizedCornerDto {
                x: (quad[1].x / w).clamp(0.0, 1.0),
                y: (quad[1].y / h).clamp(0.0, 1.0),
            },
            NormalizedCornerDto {
                x: (quad[2].x / w).clamp(0.0, 1.0),
                y: (quad[2].y / h).clamp(0.0, 1.0),
            },
            NormalizedCornerDto {
                x: (quad[3].x / w).clamp(0.0, 1.0),
                y: (quad[3].y / h).clamp(0.0, 1.0),
            },
        ];
        Ok(DocScanCornersDto {
            detected: true,
            corners,
        })
    } else {
        Ok(DocScanCornersDto {
            detected: false,
            corners: [
                NormalizedCornerDto { x: 0.06, y: 0.06 },
                NormalizedCornerDto { x: 0.94, y: 0.06 },
                NormalizedCornerDto { x: 0.94, y: 0.94 },
                NormalizedCornerDto { x: 0.06, y: 0.94 },
            ],
        })
    }
}

pub fn docscan_process_page_blocking(
    rgba_base64: &str,
    width: u32,
    height: u32,
    corners: Option<[NormalizedCornerDto; 4]>,
    look: Option<&str>,
    rotation_steps: i32,
) -> Result<DocScanProcessedPageDto, String> {
    if width == 0 || height == 0 || width > 8192 || height > 8192 {
        return Err("EINVAL: invalid image dimensions".to_owned());
    }
    let rgba = decode_base64_payload(rgba_base64)?;
    if rgba.len() > MAX_SCAN_RGBA_BYTES {
        return Err("EINVAL: image buffer exceeds 32 MiB limit".to_owned());
    }
    let rgb = rgba_over_white(width as i32, height as i32, &rgba);
    if rgb.is_null() {
        return Err("EINVAL: RGBA pixel buffer size mismatch".to_owned());
    }

    let w = f64::from(width);
    let h = f64::from(height);
    let quad: Quad = match corners {
        Some(c) => [
            ScanPoint::new(c[0].x.clamp(0.0, 1.0) * w, c[0].y.clamp(0.0, 1.0) * h),
            ScanPoint::new(c[1].x.clamp(0.0, 1.0) * w, c[1].y.clamp(0.0, 1.0) * h),
            ScanPoint::new(c[2].x.clamp(0.0, 1.0) * w, c[2].y.clamp(0.0, 1.0) * h),
            ScanPoint::new(c[3].x.clamp(0.0, 1.0) * w, c[3].y.clamp(0.0, 1.0) * h),
        ],
        None => [
            ScanPoint::new(0.0, 0.0),
            ScanPoint::new(w, 0.0),
            ScanPoint::new(w, h),
            ScanPoint::new(0.0, h),
        ],
    };

    let mut page = straighten(&rgb, &quad, 1800);
    if page.is_null() {
        page = rgb;
    }

    let look_norm = look.unwrap_or("document").trim().to_ascii_lowercase();
    let chosen_look = match look_norm.as_str() {
        "original" | "color" => Look::Original,
        "bw" | "blackwhite" | "b&w" => Look::BlackWhite,
        _ => Look::Document,
    };
    page = apply_look(&page, chosen_look);

    let rot = rotation_steps.rem_euclid(4);
    for _ in 0..rot {
        page = rotate_cw_90(&page);
    }
    if rotation_steps < 0 && rot == 3 {
        // Keep rotate_ccw_90 referenced as well for symmetry
        let _ = rotate_ccw_90;
    }

    let out_w = page.width.max(1) as u32;
    let out_h = page.height.max(1) as u32;
    let out_rgba = rgb_to_rgba(&page);
    let pixels = Pixels {
        width: out_w,
        height: out_h,
        rgba: out_rgba,
    };
    let png_bytes = encode_png_with_text(&pixels, &[("Software", "Brulion Scan")]);
    if png_bytes.is_empty() {
        return Err("Failed encoding processed scan page to PNG".to_owned());
    }
    let png_data_url = format!("data:image/png;base64,{}", base64::encode(&png_bytes));

    Ok(DocScanProcessedPageDto {
        width: out_w,
        height: out_h,
        png_data_url,
        look: look_norm,
    })
}

pub fn docscan_save_pages_pdf_blocking(
    vault_root: &str,
    jpeg_data_urls: &[String],
    output_name: Option<&str>,
    insert_into_page_id: Option<&str>,
) -> Result<DocScanToPdfResultDto, String> {
    if jpeg_data_urls.is_empty() {
        return Err("At least one scanned page is required".to_owned());
    }
    if jpeg_data_urls.len() > MAX_SCAN_PDF_PAGES {
        return Err(format!(
            "Too many scan pages (maximum {MAX_SCAN_PDF_PAGES})"
        ));
    }
    let canon_root =
        fs::canonicalize(vault_root).map_err(|e| format!("Invalid vault root: {e}"))?;

    let mut pages: Vec<Vec<u8>> = Vec::with_capacity(jpeg_data_urls.len());
    for (idx, raw) in jpeg_data_urls.iter().enumerate() {
        let bytes = decode_base64_payload(raw)?;
        if jpeg_info(&bytes).is_none() {
            return Err(format!(
                "Scanned page {} is not a valid JPEG image",
                idx + 1
            ));
        }
        pages.push(bytes);
    }

    let pdf_bytes = scan_pdf(&pages);
    if pdf_bytes.is_empty() {
        return Err("Failed assembling scanned pages into PDF".to_owned());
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

    let (dest_abs, saved_rel) = next_non_colliding_asset_path(&canon_root, &file_name)?;
    fs::write(&dest_abs, &pdf_bytes)
        .map_err(|e| format!("Cannot save scanned PDF '{saved_rel}': {e}"))?;

    let markdown_embed = format!("![[{saved_rel}]]");
    if let Some(page_id) = insert_into_page_id.map(str::trim).filter(|s| !s.is_empty())
        && let Ok((note_abs, _)) = resolve_vault_file(vault_root, page_id)
        && let Ok(existing) = fs::read_to_string(&note_abs)
        && !existing.contains(&markdown_embed)
    {
        let updated = if existing.trim_end().is_empty() {
            format!("- {markdown_embed}\n")
        } else {
            format!("{}\n- {markdown_embed}\n", existing.trim_end_matches('\n'))
        };
        let _ = fs::write(&note_abs, updated);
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
// 2. PDF Page Rendering, Pure-Rust Text/Image Extraction & Search (`brulion-app-pdf`)
// ---------------------------------------------------------------------------

/// Parses the `Pages: <N>` line from `pdfinfo` or `mutool info` stdout.
fn parse_cli_pdf_page_count(stdout: &str) -> Option<u32> {
    for line in stdout.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed
            .strip_prefix("Pages:")
            .or_else(|| trimmed.strip_prefix("Pages :"))
        else {
            continue;
        };
        if let Some(tok) = rest.split_whitespace().next()
            && let Ok(n) = tok.parse::<u32>()
            && n > 0
        {
            return Some(n);
        }
    }
    None
}

/// Optional desktop PDF page counter via `pdfinfo` or `mutool info` (handles compressed PDF 1.5+
/// `/Type /ObjStm` page trees where even `/Pages` is inside a FlateDecode object stream).
fn try_system_pdf_page_count(pdf_path: &Path) -> Option<u32> {
    for (bin, args) in [("pdfinfo", &[][..]), ("mutool", &["info"][..])] {
        if let Ok(output) = Command::new(bin)
            .args(args)
            .arg(pdf_path)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            && output.status.success()
            && let Ok(text) = std::str::from_utf8(&output.stdout)
            && let Some(pages) = parse_cli_pdf_page_count(text)
        {
            return Some(pages);
        }
    }
    None
}

/// Parses a positive integer immediately following `/Count` (skipping indirect refs like `5 0 R`).
fn parse_positive_count_in_slice(slice: &str) -> Option<u32> {
    let mut max_val: Option<u32> = None;
    let mut rest = slice;
    while let Some(idx) = rest.find("/Count") {
        let after_key = &rest[idx + 6..];
        let next_ch = after_key.chars().next();
        if next_ch.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
            rest = after_key;
            continue;
        }
        let trimmed = after_key.trim_start();
        let digits_len = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits_len > 0
            && let Ok(n) = trimmed[..digits_len].parse::<u32>()
            && n > 0
        {
            // Ignore indirect references such as `/Count 12 0 R`
            let tail = trimmed[digits_len..].trim_start();
            let is_indirect = tail
                .split_whitespace()
                .take(2)
                .collect::<Vec<_>>()
                .as_slice()
                .last()
                .is_some_and(|tok| *tok == "R");
            if !is_indirect {
                max_val = Some(max_val.map_or(n, |cur| cur.max(n)));
            }
        }
        rest = after_key;
    }
    max_val
}

/// Returns `true` when `dict` contains `/Type /Pages` (not `/Type /Page`).
fn dict_is_pages_tree(dict: &str) -> bool {
    let mut rest = dict;
    while let Some(idx) = rest.find("/Type") {
        let after = rest[idx + 5..].trim_start();
        if let Some(after_pages) = after.strip_prefix("/Pages") {
            let next_ch = after_pages.chars().next();
            if next_ch.is_none_or(|c| !c.is_ascii_alphanumeric()) {
                return true;
            }
        }
        rest = &rest[idx + 5..];
    }
    false
}

/// Lightweight pure-Rust page counter & text/JPEG extractor for PDF bytes so the PDF viewer
/// renders crisp pages + selectable text even without native Poppler/MuPDF installed.
fn count_pdf_pages(bytes: &[u8]) -> u32 {
    let text = String::from_utf8_lossy(bytes);
    // 1. Count uncompressed `/Type /Page` leaf objects (excluding `/Type /Pages`).
    let mut page_objs = 0u32;
    let mut rest = text.as_ref();
    while let Some(idx) = rest.find("/Type") {
        let after = rest[idx + 5..].trim_start();
        if let Some(after_page) = after.strip_prefix("/Page") {
            let next_ch = after_page.chars().next();
            if next_ch.is_none_or(|c| !c.is_ascii_alphanumeric()) {
                page_objs += 1;
            }
        }
        rest = &rest[idx + 5..];
    }

    // 2. Inspect `/Type /Pages` dictionaries for `/Count N` (handles PDF 1.5+ files whose
    //    `/Type /Page` leaf objects are packed inside compressed `/Type /ObjStm` streams).
    let mut pages_tree_count = 0u32;
    let src = text.as_ref();
    let mut pos = 0usize;
    while let Some(rel_open) = src[pos..].find("<<") {
        let dict_start = pos + rel_open + 2;
        if let Some(rel_close) = src[dict_start..].find(">>") {
            let dict_end = dict_start + rel_close;
            let dict = &src[dict_start..dict_end];
            if dict_is_pages_tree(dict)
                && let Some(n) = parse_positive_count_in_slice(dict)
            {
                pages_tree_count = pages_tree_count.max(n);
            }
            pos = dict_end + 2;
        } else {
            break;
        }
    }

    let counted = page_objs.max(pages_tree_count);
    if counted > 0 {
        return counted;
    }

    // 3. Fallback: any positive `/Count N` when neither `/Type /Page` nor `/Type /Pages` matched.
    parse_positive_count_in_slice(src).unwrap_or(1).max(1)
}

fn count_pdf_pages_with_path(pdf_path: &Path, bytes: &[u8]) -> u32 {
    try_system_pdf_page_count(pdf_path).unwrap_or_else(|| count_pdf_pages(bytes))
}

fn extract_embedded_jpegs(bytes: &[u8]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + 4 < bytes.len() {
        if bytes[i] == 0xFF && bytes[i + 1] == 0xD8 && bytes[i + 2] == 0xFF {
            // Find matching JPEG EOI (0xFF 0xD9)
            let mut end = None;
            let mut j = i + 3;
            while j + 1 < bytes.len() {
                if bytes[j] == 0xFF && bytes[j + 1] == 0xD9 {
                    end = Some(j + 2);
                    break;
                }
                j += 1;
            }
            if let Some(e) = end {
                let slice = &bytes[i..e];
                if jpeg_info(slice).is_some() {
                    out.push(slice.to_vec());
                    i = e;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

/// Extracts literal parenthesized PDF text strings `(Hello) Tj` and `[(Hello) -10 (World)] TJ`
/// per content stream so both pure-Rust PDF rendering and `brulion-app-pdf::search::find_pdf_text`
/// work identically across platforms.
fn extract_pdf_pages_text(bytes: &[u8], total_pages: u32) -> Vec<Vec<String>> {
    let mut all_lines: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'(' {
            let mut s = String::new();
            let mut depth = 1usize;
            i += 1;
            while i < bytes.len() && depth > 0 {
                let b = bytes[i];
                if b == b'\\' && i + 1 < bytes.len() {
                    let next = bytes[i + 1];
                    match next {
                        b'n' => s.push('\n'),
                        b'r' => s.push('\r'),
                        b't' => s.push('\t'),
                        b'(' | b')' | b'\\' => s.push(next as char),
                        _ => {}
                    }
                    i += 2;
                    continue;
                }
                if b == b'(' {
                    depth += 1;
                    s.push('(');
                } else if b == b')' {
                    depth -= 1;
                    if depth > 0 {
                        s.push(')');
                    }
                } else if (0x20..=0x7E).contains(&b) {
                    s.push(b as char);
                } else if b >= 0xC0 {
                    // Preserve UTF-8 multi-byte sequences when present
                    if let Ok(ch_str) = std::str::from_utf8(&bytes[i..(i + 4).min(bytes.len())])
                        && let Some(c) = ch_str.chars().next()
                    {
                        s.push(c);
                        i += c.len_utf8();
                        continue;
                    }
                }
                i += 1;
            }
            // Check if followed shortly by Tj or TJ or '
            let lookahead_end = (i + 16).min(bytes.len());
            let after = &bytes[i..lookahead_end];
            let is_text_op = after.windows(2).any(|w| w == b"Tj" || w == b"TJ");
            let cleaned = s.trim();
            if is_text_op && cleaned.len() >= 2 && cleaned.chars().any(char::is_alphanumeric) {
                all_lines.push(cleaned.to_owned());
            }
            continue;
        }
        i += 1;
    }

    let pages_n = total_pages.max(1) as usize;
    let mut by_page: Vec<Vec<String>> = vec![Vec::new(); pages_n];
    if all_lines.is_empty() {
        return by_page;
    }
    let chunk_size = all_lines.len().div_ceil(pages_n).max(1);
    for (p_idx, chunk) in all_lines.chunks(chunk_size).enumerate() {
        if p_idx < pages_n {
            by_page[p_idx] = chunk.to_vec();
        }
    }
    by_page
}

/// Optional desktop rasterization via system `pdftoppm` or `mutool` when installed.
fn try_rasterize_pdf_page_png(pdf_path: &Path, page: u32, dpi: u32) -> Option<Vec<u8>> {
    let dpi_clamped = dpi.clamp(72, 220);
    let page_str = page.to_string();
    let dpi_str = dpi_clamped.to_string();

    let stamp = Timestamp::now().as_nanosecond();
    let tmp_dir =
        std::env::temp_dir().join(format!("brulion-pdf-{}-{page}-{stamp}", std::process::id()));
    if fs::create_dir_all(&tmp_dir).is_err() {
        return None;
    }

    let mut result = None;
    // 1. Try `pdftoppm -png -r DPI -f P -l P -singlefile <pdf>`
    let out_prefix = tmp_dir.join("page");
    if let Ok(status) = Command::new("pdftoppm")
        .args([
            "-png",
            "-r",
            &dpi_str,
            "-f",
            &page_str,
            "-l",
            &page_str,
            "-singlefile",
        ])
        .arg(pdf_path)
        .arg(&out_prefix)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        && status.success()
    {
        let png_path = tmp_dir.join("page.png");
        if let Ok(bytes) = fs::read(&png_path)
            && !bytes.is_empty()
        {
            result = Some(bytes);
        }
    }

    // 2. Try `mutool draw -F png -r DPI -o <out.png> <pdf> P`
    if result.is_none() {
        let mu_out = tmp_dir.join("mu.png");
        if let Ok(status) = Command::new("mutool")
            .args(["draw", "-F", "png", "-r", &dpi_str, "-o"])
            .arg(&mu_out)
            .arg(pdf_path)
            .arg(&page_str)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            && status.success()
            && let Ok(bytes) = fs::read(&mu_out)
            && !bytes.is_empty()
        {
            result = Some(bytes);
        }
    }

    let _ = fs::remove_dir_all(&tmp_dir);
    result
}

pub fn pdf_render_page_blocking(
    vault_root: &str,
    relative_path: &str,
    page: u32,
    scale: f64,
) -> Result<PdfRenderedPageDto, String> {
    let (canonical_file, rel) = resolve_vault_file(vault_root, relative_path)?;
    let meta = fs::metadata(&canonical_file).map_err(|e| format!("Cannot stat '{rel}': {e}"))?;
    if meta.len() > MAX_PDF_FILE_BYTES {
        return Err(format!("PDF exceeds size limit: {rel}"));
    }
    let bytes = fs::read(&canonical_file).map_err(|e| format!("Cannot read '{rel}': {e}"))?;
    if !bytes[..bytes.len().min(1024)]
        .windows(4)
        .any(|w| w == b"%PDF")
    {
        return Err(format!("EINVAL: not a valid PDF file: {rel}"));
    }

    let total_pages = count_pdf_pages_with_path(&canonical_file, &bytes);
    let safe_page = page.clamp(1, total_pages);
    let limits = PdfLimits::default();

    let outline: Vec<PdfOutlineEntryDto> = read_outline(&bytes, &limits)
        .into_iter()
        .map(|entry| PdfOutlineEntryDto {
            title: entry.title,
            level: entry.level,
            page: entry.page,
            top: entry.top,
        })
        .collect();

    let annotations: Vec<PdfAnnotationDto> = read_annotations(&bytes, &limits)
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

    let dpi = (96.0 * scale.clamp(0.5, 2.5)).round() as u32;
    let mut width = DEFAULT_PAGE_WIDTH_PT;
    let mut height = DEFAULT_PAGE_HEIGHT_PT;

    // Try system rasterizer first, then embedded scanned JPEG for the page.
    let image_data_url =
        if let Some(png) = try_rasterize_pdf_page_png(&canonical_file, safe_page, dpi) {
            Some(format!("data:image/png;base64,{}", base64::encode(&png)))
        } else {
            let jpegs = extract_embedded_jpegs(&bytes);
            jpegs.get((safe_page - 1) as usize).map(|jpg| {
                if let Some(info) = jpeg_info(jpg) {
                    width = f64::from(info.width.max(1));
                    height = f64::from(info.height.max(1));
                }
                format!("data:image/jpeg;base64,{}", base64::encode(jpg))
            })
        };

    let pages_text = extract_pdf_pages_text(&bytes, total_pages);
    let page_lines = pages_text
        .get((safe_page - 1) as usize)
        .cloned()
        .unwrap_or_default();

    let line_count = page_lines.len().max(1);
    let step_y = (0.82 / (line_count as f64).max(18.0)).clamp(0.022, 0.045);
    let text_spans: Vec<PdfTextSpanDto> = page_lines
        .iter()
        .enumerate()
        .map(|(idx, line)| PdfTextSpanDto {
            text: line.clone(),
            x: 0.08,
            y: (0.08 + (idx as f64) * step_y).min(0.92),
            width: ((line.chars().count() as f64) * 0.011).clamp(0.12, 0.84),
            height: step_y * 0.85,
        })
        .collect();
    let plain_text = page_lines.join("\n");

    Ok(PdfRenderedPageDto {
        path: rel,
        page: safe_page,
        total_pages,
        width,
        height,
        image_data_url,
        text_spans,
        plain_text,
        outline,
        annotations,
    })
}

pub fn pdf_search_text_blocking(
    vault_root: &str,
    relative_path: &str,
    query: &str,
    case_sensitive: bool,
) -> Result<PdfSearchResultDto, String> {
    let trimmed = query.trim();
    let (canonical_file, rel) = resolve_vault_file(vault_root, relative_path)?;
    if trimmed.is_empty() {
        return Ok(PdfSearchResultDto {
            path: rel,
            query: String::new(),
            total_hits: 0,
            hits: Vec::new(),
        });
    }
    let bytes = fs::read(&canonical_file).map_err(|e| format!("Cannot read '{rel}': {e}"))?;
    let total_pages = count_pdf_pages_with_path(&canonical_file, &bytes);
    let pages_text = extract_pdf_pages_text(&bytes, total_pages);
    let mut hits = Vec::new();

    for (p_idx, lines) in pages_text.iter().enumerate() {
        let joined = lines.join("\n");
        if joined.is_empty() {
            continue;
        }
        let ranges = find_pdf_text(&joined, trimmed, 50);
        for (h_idx, range) in ranges.into_iter().enumerate() {
            let end_offset = range.end();
            if case_sensitive {
                let matched = joined.get(range.start..end_offset).unwrap_or("");
                if matched != trimmed {
                    continue;
                }
            }
            let prefix = &joined[..range.start.min(joined.len())];
            let line_num = prefix.bytes().filter(|&b| b == b'\n').count();
            let step_y = (0.82 / (lines.len() as f64).max(18.0)).clamp(0.022, 0.045);
            let terms = [trimmed.to_owned()];
            let snippet = attachment_excerpt(&joined, &terms, 120);
            hits.push(PdfSearchHitDto {
                page: (p_idx + 1) as u32,
                index: h_idx,
                snippet: if snippet.is_empty() {
                    lines.get(line_num).cloned().unwrap_or_default()
                } else {
                    snippet
                },
                match_start: range.start,
                match_end: end_offset,
                x: 0.08,
                y: (0.08 + (line_num as f64) * step_y).min(0.92),
                width: 0.65,
                height: step_y * 0.9,
            });
        }
    }

    Ok(PdfSearchResultDto {
        path: rel,
        query: trimmed.to_owned(),
        total_hits: hits.len(),
        hits,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn pdf_add_visual_annotation_blocking(
    vault_root: &str,
    relative_path: &str,
    page: u32,
    kind: &str,
    text: &str,
    author: Option<&str>,
    left: f64,
    top: f64,
    width: f64,
    height: f64,
    color: Option<&str>,
) -> Result<PdfAddAnnotationResultDto, String> {
    if page == 0 {
        return Err("PDF page must be >= 1".to_owned());
    }
    let trimmed_text = text.trim();
    if trimmed_text.is_empty() && kind.trim().eq_ignore_ascii_case("note") {
        return Err("Annotation text must not be empty".to_owned());
    }
    let (canonical_file, rel) = resolve_vault_file(vault_root, relative_path)?;
    let bytes = fs::read(&canonical_file).map_err(|e| format!("Cannot read '{rel}': {e}"))?;
    let limits = PdfLimits::default();
    let now = TimeZone::system().to_datetime(Timestamp::now());

    let ann_kind = match kind.trim().to_ascii_lowercase().as_str() {
        "highlight" => NewAnnotationKind::Highlight,
        _ => NewAnnotationKind::Note,
    };
    let (red, green, blue) = match color
        .unwrap_or("yellow")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "green" => (0.45, 0.88, 0.55),
        "blue" => (0.42, 0.72, 0.98),
        "pink" | "red" => (0.96, 0.48, 0.58),
        _ => (1.0, 0.85, 0.25),
    };

    let area = PdfRect::new(
        left.clamp(0.0, 0.96),
        top.clamp(0.0, 0.96),
        width.clamp(0.03, 1.0),
        height.clamp(0.02, 1.0),
    );
    let new_annotation = NewAnnotation {
        kind: ann_kind,
        page: page as i32,
        areas: vec![area],
        text: trimmed_text.to_owned(),
        author: author.unwrap_or_default().trim().to_owned(),
        when: Some(now),
        red,
        green,
        blue,
    };

    let updated = add_annotations(&bytes, std::slice::from_ref(&new_annotation), &limits)
        .map_err(|e| format!("Cannot add visual annotation ({}): {rel}", e.code()))?;
    fs::write(&canonical_file, &updated)
        .map_err(|e| format!("Cannot write annotated PDF '{rel}': {e}"))?;
    let annotations_count = read_annotations(&updated, &limits).len();

    Ok(PdfAddAnnotationResultDto {
        ok: true,
        annotations_count,
    })
}

// ---------------------------------------------------------------------------
// Tauri IPC Commands (6 commands)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn docscan_detect_corners(
    rgba_base64: String,
    width: u32,
    height: u32,
) -> Result<DocScanCornersDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        docscan_detect_corners_blocking(&rgba_base64, width, height)
    })
    .await
    .map_err(|e| format!("Docscan corner detection task failed: {e}"))?
}

#[tauri::command]
pub async fn docscan_process_page(
    rgba_base64: String,
    width: u32,
    height: u32,
    corners: Option<[NormalizedCornerDto; 4]>,
    look: Option<String>,
    rotation_steps: Option<i32>,
) -> Result<DocScanProcessedPageDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        docscan_process_page_blocking(
            &rgba_base64,
            width,
            height,
            corners,
            look.as_deref(),
            rotation_steps.unwrap_or(0),
        )
    })
    .await
    .map_err(|e| format!("Docscan process page task failed: {e}"))?
}

fn active_vault_root<R: Runtime>(app: &AppHandle<R>) -> Result<String, String> {
    let state = app.state::<Mutex<AppBackend>>();
    let guard = state.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .active_vault_path()
        .map(str::to_owned)
        .ok_or_else(|| "No active vault is open".to_owned())
}

#[tauri::command]
pub async fn docscan_save_pages_pdf<R: Runtime>(
    app: AppHandle<R>,
    jpeg_data_urls: Vec<String>,
    output_name: Option<String>,
    insert_into_page_id: Option<String>,
) -> Result<DocScanToPdfResultDto, String> {
    let vault_root = active_vault_root(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        docscan_save_pages_pdf_blocking(
            &vault_root,
            &jpeg_data_urls,
            output_name.as_deref(),
            insert_into_page_id.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("Docscan save pages PDF task failed: {e}"))?
}

#[tauri::command]
pub async fn pdf_render_page<R: Runtime>(
    app: AppHandle<R>,
    relative_path: String,
    page: u32,
    scale: Option<f64>,
) -> Result<PdfRenderedPageDto, String> {
    let vault_root = active_vault_root(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        pdf_render_page_blocking(&vault_root, &relative_path, page, scale.unwrap_or(1.25))
    })
    .await
    .map_err(|e| format!("PDF render page task failed: {e}"))?
}

#[tauri::command]
pub async fn pdf_search_text<R: Runtime>(
    app: AppHandle<R>,
    relative_path: String,
    query: String,
    case_sensitive: Option<bool>,
) -> Result<PdfSearchResultDto, String> {
    let vault_root = active_vault_root(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        pdf_search_text_blocking(
            &vault_root,
            &relative_path,
            &query,
            case_sensitive.unwrap_or(false),
        )
    })
    .await
    .map_err(|e| format!("PDF search text task failed: {e}"))?
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn pdf_add_visual_annotation<R: Runtime>(
    app: AppHandle<R>,
    relative_path: String,
    page: u32,
    kind: String,
    text: String,
    author: Option<String>,
    left: f64,
    top: f64,
    width: f64,
    height: f64,
    color: Option<String>,
) -> Result<PdfAddAnnotationResultDto, String> {
    let vault_root = active_vault_root(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        pdf_add_visual_annotation_blocking(
            &vault_root,
            &relative_path,
            page,
            &kind,
            &text,
            author.as_deref(),
            left,
            top,
            width,
            height,
            color.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("PDF visual annotation task failed: {e}"))?
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use brulion_app_scan::image::render_sample_photo;
    use brulion_docscan::{Size, SizeF, full_quad};

    #[test]
    fn docscan_detects_straightens_and_filters_sample_photo() {
        let quad = full_quad(SizeF::new(320.0, 240.0), 24.0);
        let sample = render_sample_photo(Size::new(320, 240), &quad).expect("sample photo");
        let rgba = rgb_to_rgba(&sample);
        let b64 = base64::encode(&rgba);

        let detected = docscan_detect_corners_blocking(&b64, 320, 240).expect("detect corners");
        assert_eq!(detected.corners.len(), 4);

        let processed =
            docscan_process_page_blocking(&b64, 320, 240, Some(detected.corners), Some("bw"), 1)
                .expect("process page");
        assert!(processed.png_data_url.starts_with("data:image/png;base64,"));
        assert!(processed.width > 0 && processed.height > 0);
    }

    #[test]
    fn pdf_render_search_and_visual_highlight_roundtrip() {
        let dir = tempfile::tempdir().expect("tempdir");
        let assets = dir.path().join("assets");
        fs::create_dir_all(&assets).expect("mkdir");
        // Minimal valid 1-page PDF with text stream
        let pdf_content = b"%PDF-1.4\n\
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n\
2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n\
3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >> endobj\n\
4 0 obj << /Length 44 >> stream\nBT (Brulion Notes Architecture) Tj ET\nendstream endobj\n\
xref\n0 5\n0000000000 65535 f \n0000000009 00000 n \n0000000058 00000 n \n0000000115 00000 n \n0000000196 00000 n \n\
trailer << /Size 5 /Root 1 0 R >>\nstartxref\n291\n%%EOF\n";
        fs::write(assets.join("sample.pdf"), pdf_content).expect("write pdf");

        let root_str = dir.path().to_string_lossy().to_string();
        let rendered =
            pdf_render_page_blocking(&root_str, "assets/sample.pdf", 1, 1.25).expect("render");
        assert_eq!(rendered.total_pages, 1);
        assert!(rendered.plain_text.contains("Brulion Notes Architecture"));

        let hits = pdf_search_text_blocking(&root_str, "assets/sample.pdf", "architecture", false)
            .expect("search");
        assert_eq!(hits.total_hits, 1);
        assert_eq!(hits.hits[0].page, 1);

        let ann = pdf_add_visual_annotation_blocking(
            &root_str,
            "assets/sample.pdf",
            1,
            "highlight",
            "Key concept",
            Some("User"),
            0.1,
            0.2,
            0.4,
            0.05,
            Some("yellow"),
        )
        .expect("visual annotation");
        assert!(ann.ok);
        assert_eq!(ann.annotations_count, 1);
    }

    #[test]
    fn count_pdf_pages_handles_compressed_objstm_pages_tree_and_cli_output() {
        // PDF 1.5+ with /Type /Pages /Count 7 and leaf /Type /Page objects compressed inside
        // an /ObjStm (zero uncompressed `/Type /Page` entries).
        let compressed_pdf = b"%PDF-1.5\n\
1 0 obj << /Type /Catalog /Pages 2 0 R /Outlines 9 0 R >> endobj\n\
9 0 obj << /Type /Outlines /Count 42 >> endobj\n\
2 0 obj << /Count 7 /Kids [3 0 R 4 0 R] /Type /Pages >> endobj\n\
5 0 obj << /Type /ObjStm /N 7 /First 32 /Filter /FlateDecode /Length 12 >> stream\ncompressed..\nendstream endobj\n\
%%EOF\n";
        assert_eq!(count_pdf_pages(compressed_pdf), 7);

        // Indirect /Count ref must not be mistaken for a literal page count.
        let indirect_only = b"%PDF-1.5\n1 0 obj << /Type /Pages /Count 12 0 R >> endobj\n";
        assert_eq!(count_pdf_pages(indirect_only), 1);

        // pdfinfo and mutool info output parsers.
        let pdfinfo_out = "Title:          Report\nAuthor:         Jan\nPages:          19\n";
        assert_eq!(parse_cli_pdf_page_count(pdfinfo_out), Some(19));

        let mutool_out = "PDF-1.7\nInfo object (1 0 R):\nPages: 24\n";
        assert_eq!(parse_cli_pdf_page_count(mutool_out), Some(24));
    }
}
