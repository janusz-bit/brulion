//! PDF viewer picture request parsing, pixel sizing, and rendering (`src/app/pdf/pdfpicture.{h,cpp}`).
//!
//! Parses the identifier part of `image://pdfview/<id>`:
//!
//! ```text
//! <absolute file, percent-encoded>?page=N&v=<mtime-size>&w=<full logical width>&h=<full logical height>[&clip=x,y,cw,ch]
//! ```
//!
//! Enforces absolute `.pdf` paths without `..` segments or NULs, finite positive dimensions,
//! [`MAX_PDF_FULL_SIDE`], and [`MAX_PDF_CLIP_PIXELS`]. A page that fails to draw returns the
//! 16×16 light-grey placeholder ([`failed_picture`]) and reports the failure to [`PdfReaderPool`].

use std::sync::atomic::{AtomicBool, Ordering};

use brulion_qt::geom::{Rect, Size, qmax};
use brulion_qt::{ends_with_ignoring_case, percent_decoded, string_to_i32, to_double};
use brulion_qurl::UrlQuery;
use brulion_util::pixels::Pixels;

use crate::backend::{IntRect, IntSize, MAX_PDF_CLIP_PIXELS, MAX_PDF_FULL_SIDE, failed_picture};
use crate::pool::PdfReaderPool;

/// Parsed `image://pdfview/<id>` request (`brulion::pdfview::PdfPictureRequest`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PdfPictureRequest {
    pub valid: bool,
    pub file: String,
    /// 1-based page number.
    pub page: i32,
    pub version: String,
    /// Full page logical size.
    pub full: Size,
    /// Optional page-local logical clip rectangle (empty: whole page).
    pub clip: Rect,
}

fn positive(v: f64) -> bool {
    v.is_finite() && v > 0.0
}

/// Checks whether `path` is an absolute path (POSIX `/...`, Windows drive `X:/...` or `X:\...`,
/// or UNC `\\...`).
fn is_absolute_path(path: &str) -> bool {
    let b = path.as_bytes();
    if b.is_empty() {
        return false;
    }
    if b[0] == b'/' {
        return true;
    }
    if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'/' || b[2] == b'\\')
    {
        return true;
    }
    b.len() >= 2 && b[0] == b'\\' && b[1] == b'\\'
}

/// Parses a picture request id (`brulion::pdfview::parsePictureId`).
pub fn parse_picture_id(id: &str) -> PdfPictureRequest {
    let mut out = PdfPictureRequest::default();
    let (path_part, query_part) = match id.find('?') {
        Some(q) => (&id[..q], &id[q + 1..]),
        None => (id, ""),
    };
    out.file = percent_decoded(path_part);
    if out.file.is_empty()
        || !is_absolute_path(&out.file)
        || out.file.contains('\0')
        || !ends_with_ignoring_case(&out.file, ".pdf")
    {
        return out;
    }
    for segment in out.file.split(['/', '\\']) {
        if segment == ".." {
            return out;
        }
    }
    let query = UrlQuery::from_query(query_part);
    out.page = string_to_i32(&query.query_item_value("page")).unwrap_or(0);
    out.version = query.query_item_value_decoded("v");
    let w = to_double(&query.query_item_value("w"));
    let h = to_double(&query.query_item_value("h"));
    let (Some(w), Some(h)) = (w, h) else {
        return out;
    };
    out.full = Size::new(w, h);
    if out.page < 1 || !positive(out.full.width) || !positive(out.full.height) {
        return out;
    }
    let clip = query.query_item_value("clip");
    if !clip.is_empty() {
        let parts: Vec<&str> = clip.split(',').collect();
        if parts.len() != 4 {
            return out;
        }
        let mut vals = [0.0f64; 4];
        for (slot, part) in vals.iter_mut().zip(parts.iter()) {
            let Some(v) = to_double(part) else {
                return out;
            };
            if !v.is_finite() {
                return out;
            }
            *slot = v;
        }
        out.clip = Rect::new(vals[0], vals[1], vals[2], vals[3]);
        if !positive(out.clip.width()) || !positive(out.clip.height()) {
            return out;
        }
    }
    out.valid = true;
    out
}

/// Computes pixel dimensions `(full, clip)` for `request` and `requested_size`
/// (`brulion::pdfview::picturePixels`).
///
/// Returns `None` if `request` is invalid, the clip lies outside the page, or the pixel count
/// exceeds [`MAX_PDF_CLIP_PIXELS`]. `clip` is null (`IntRect::default()`) when the whole page is
/// requested.
pub fn picture_pixels(
    request: &PdfPictureRequest,
    requested_size: IntSize,
) -> Option<(IntSize, IntRect)> {
    if !request.valid {
        return None;
    }
    let logical = if request.clip.is_empty() {
        request.full
    } else {
        request.clip.size()
    };
    let ratio = if requested_size.width > 0 {
        f64::from(requested_size.width) / logical.width
    } else if requested_size.height > 0 {
        f64::from(requested_size.height) / logical.height
    } else {
        1.0
    };
    if !positive(ratio) {
        return None;
    }
    let mut page_w = request.full.width * ratio;
    let mut page_h = request.full.height * ratio;
    let long_side = qmax(page_w, page_h);
    let mut shrink = 1.0;
    if long_side > f64::from(MAX_PDF_FULL_SIDE) {
        shrink = f64::from(MAX_PDF_FULL_SIDE) / long_side;
        page_w *= shrink;
        page_h *= shrink;
    }
    let full = IntSize::new(
        (page_w.round() as i64).clamp(1, i64::from(MAX_PDF_FULL_SIDE)) as i32,
        (page_h.round() as i64).clamp(1, i64::from(MAX_PDF_FULL_SIDE)) as i32,
    );
    let clip = if request.clip.is_empty() {
        IntRect::default()
    } else {
        let k = ratio * shrink;
        let c = Rect::new(
            request.clip.x * k,
            request.clip.y * k,
            request.clip.w * k,
            request.clip.h * k,
        );
        let aligned = IntRect::to_aligned_rect(c).intersected(IntRect::from_origin_size(full));
        if aligned.is_empty() {
            return None;
        }
        aligned
    };
    let result = if clip.is_empty() { full } else { clip.size() };
    if result.area() > MAX_PDF_CLIP_PIXELS {
        return None;
    }
    Some((full, clip))
}

/// Renders `request` at `(full, clip)` using a reader leased from `pool`
/// (`brulion::pdfview::renderPicture`).
///
/// Returns null [`Pixels`] once `cancelled` is set; on render failure reports the failure to `pool`
/// and returns [`failed_picture`].
pub fn render_picture(
    pool: &PdfReaderPool,
    request: &PdfPictureRequest,
    full: IntSize,
    clip: IntRect,
    cancelled: &AtomicBool,
) -> Pixels {
    let mut image = Pixels::default();
    let mut failed = false;
    if !cancelled.load(Ordering::Acquire) {
        let pw = pool.password(&request.file);
        match pool.acquire(&request.file, &request.version, &pw) {
            Ok((mut lease, _)) => {
                if request.page <= lease.page_count() && !cancelled.load(Ordering::Acquire) {
                    image = lease.render(request.page, full, clip);
                    failed = image.is_null();
                } else if !cancelled.load(Ordering::Acquire) {
                    failed = true;
                }
            }
            Err(_) => {
                if !cancelled.load(Ordering::Acquire) {
                    failed = true;
                }
            }
        }
    }
    if failed {
        pool.report_failure(&request.file, &request.version, request.page);
        image = failed_picture();
    }
    image
}
