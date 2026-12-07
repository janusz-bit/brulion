//! Pure preview-provider rules (`src/app/drawing/drawingimageprovider.{h,cpp}`,
//! `pdfpageimageprovider.{h,cpp}`): preview URL construction and parsing, path safety checks,
//! aspect-preserving size fitting, SVG frame fitting, dark-edge detection and scene vs. export
//! routing. Rasterization of foreign SVGs and PDF pages stays in the host.

use brulion_drawing::drawingfile::{DrawingFile, FileFormat, preview_drawing, read_drawing_file};
use brulion_drawing::excalidrawmd::embedded_file_entry;
use brulion_drawing::geom::{Point, Rect, Size, qmin};
use brulion_drawing::model::{Drawing, editable};
use brulion_drawing::palette::{Rgba, dark_svg, luminance, over, renders_dark};
use brulion_drawing::svgwrite::picture_rect;
use brulion_qt::{ends_with_ignoring_case, percent_decoded, percent_encoded, string_to_i32};
use brulion_util::pixels::{Pixels, straight_rgba};

/// Largest drawing file read by the preview provider (64 MiB).
pub const MAX_PREVIEW_FILE_BYTES: usize = 64 * 1024 * 1024;
/// Largest side of a rendered preview (px).
pub const MAX_PREVIEW_SIDE: i32 = 4096;
/// Most embedded plugin pictures loaded for one preview.
pub const MAX_EMBEDDED_PICTURES: usize = 200;
/// Default long side of a PDF page thumbnail (px).
pub const PDF_THUMBNAIL_DEFAULT_SIDE: i32 = 320;
/// Minimum long side of a PDF page thumbnail (px).
pub const PDF_THUMBNAIL_MIN_SIDE: i32 = 16;
/// Maximum long side of a PDF page thumbnail (px).
pub const PDF_THUMBNAIL_MAX_SIDE: i32 = 1600;

/// Builds `image://drawing/<encoded path>?v=<version>&dark=0|1` (`DrawingImageProvider::url`).
pub fn drawing_preview_url(absolute_path: &str, version: &str, dark: bool) -> String {
    format!(
        "image://drawing/{}?v={}&dark={}",
        percent_encoded(absolute_path),
        percent_encoded(version),
        if dark { '1' } else { '0' }
    )
}

/// Builds `image://pdfpage/<encoded path>?page=<page>&v=<version>` (`PdfPageImageProvider::url`).
pub fn pdf_page_url(absolute_path: &str, page: i32, version: &str) -> String {
    format!(
        "image://pdfpage/{}?page={page}&v={}",
        percent_encoded(absolute_path),
        percent_encoded(version)
    )
}

/// Strips `image://<provider>/` from a preview URL to obtain the id Qt Quick hands to
/// `QQuickImageProvider::requestImage`.
pub fn provider_id_from_url<'a>(url: &'a str, provider: &str) -> Option<&'a str> {
    let rest = url.strip_prefix("image://")?;
    let rest = rest.strip_prefix(provider)?;
    rest.strip_prefix('/')
}

fn is_absolute_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    if bytes[0] == b'/' || bytes[0] == b'\\' {
        return true;
    }
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'/' || bytes[2] == b'\\')
}

/// Absolute path without NUL characters or `..` segments (`safeAbsolutePath`).
pub fn safe_absolute_path(path: &str) -> bool {
    if path.is_empty() || !is_absolute_path(path) || path.contains('\0') {
        return false;
    }
    let slashes = path.replace('\\', "/");
    !slashes.split('/').any(|part| part == "..")
}

/// A safe absolute path of a drawing file (`.svg`, `.excalidraw`, `.md`).
pub fn is_drawing_path(path: &str) -> bool {
    safe_absolute_path(path)
        && (ends_with_ignoring_case(path, ".svg")
            || ends_with_ignoring_case(path, ".excalidraw")
            || ends_with_ignoring_case(path, ".md"))
}

/// A safe absolute path of a PDF file (`.pdf`).
pub fn is_pdf_preview_path(path: &str) -> bool {
    safe_absolute_path(path) && ends_with_ignoring_case(path, ".pdf")
}

fn parse_query_items(query: &str) -> Vec<(String, String)> {
    if query.is_empty() {
        return Vec::new();
    }
    query
        .split('&')
        .filter(|item| !item.is_empty())
        .map(|item| match item.find('=') {
            Some(eq) => (
                percent_decoded(&item[..eq]),
                percent_decoded(&item[eq + 1..]),
            ),
            None => (percent_decoded(item), String::new()),
        })
        .collect()
}

/// Parsed `image://drawing/...` request id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawingPreviewRequest {
    pub path: String,
    pub dark: bool,
    /// `(file_id, absolute_path)` entries from `f=` query items.
    pub embedded: Vec<(String, String)>,
}

/// Parses and validates a `DrawingImageProvider::requestImage` id.
pub fn parse_drawing_provider_id(id: &str) -> Option<DrawingPreviewRequest> {
    let (raw_path, raw_query) = match id.find('?') {
        Some(q) => (&id[..q], &id[q + 1..]),
        None => (id, ""),
    };
    let path = percent_decoded(raw_path);
    if !is_drawing_path(&path) {
        return None;
    }
    let mut dark = false;
    let mut embedded = Vec::new();
    for (key, value) in parse_query_items(raw_query) {
        if key == "dark" {
            dark = value == "1";
        } else if key == "f"
            && embedded.len() < MAX_EMBEDDED_PICTURES
            && let Some(colon) = value.find(':')
            && colon > 0
        {
            let file_id = value[..colon].to_owned();
            let file_path = value[colon + 1..].to_owned();
            if safe_absolute_path(&file_path) {
                embedded.push((file_id, file_path));
            }
        }
    }
    Some(DrawingPreviewRequest {
        path,
        dark,
        embedded,
    })
}

/// Parsed `image://pdfpage/...` request id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfThumbnailRequest {
    pub path: String,
    pub page: i32,
    pub target_side: i32,
}

/// Parses and validates a `PdfPageImageProvider::requestImage` id.
pub fn parse_pdf_provider_id(
    id: &str,
    requested_width: i32,
    requested_height: i32,
) -> Option<PdfThumbnailRequest> {
    let (raw_path, raw_query) = match id.find('?') {
        Some(q) => (&id[..q], &id[q + 1..]),
        None => (id, ""),
    };
    let path = percent_decoded(raw_path);
    if !is_pdf_preview_path(&path) {
        return None;
    }
    let page = parse_query_items(raw_query)
        .into_iter()
        .find(|(k, _)| k == "page")
        .and_then(|(_, v)| string_to_i32(&v))
        .unwrap_or(0);
    if page < 1 {
        return None;
    }
    let asked = requested_width.max(requested_height);
    let target_side = if asked > 0 {
        asked
    } else {
        PDF_THUMBNAIL_DEFAULT_SIDE
    }
    .clamp(PDF_THUMBNAIL_MIN_SIDE, PDF_THUMBNAIL_MAX_SIDE);
    Some(PdfThumbnailRequest {
        path,
        page,
        target_side,
    })
}

/// Fits `natural` into `requested` while preserving aspect ratio and capping at
/// [`MAX_PREVIEW_SIDE`] (`drawingimageprovider.cpp` `fitted`).
pub fn fitted_preview_size(
    natural: Size,
    requested_width: i32,
    requested_height: i32,
) -> Option<(i32, i32)> {
    if natural.is_empty() || !natural.width.is_finite() || !natural.height.is_finite() {
        return None;
    }
    let mut k = 1.0;
    if requested_width > 0 && requested_height > 0 {
        k = qmin(
            f64::from(requested_width) / natural.width,
            f64::from(requested_height) / natural.height,
        );
    } else if requested_width > 0 {
        k = f64::from(requested_width) / natural.width;
    } else if requested_height > 0 {
        k = f64::from(requested_height) / natural.height;
    }
    let side = f64::from(MAX_PREVIEW_SIDE);
    k = qmin(k, qmin(side / natural.width, side / natural.height));
    let w = ((natural.width * k).round() as i32).clamp(1, MAX_PREVIEW_SIDE);
    let h = ((natural.height * k).round() as i32).clamp(1, MAX_PREVIEW_SIDE);
    Some((w, h))
}

/// The scene frame shown when an SVG drawing names its own pixel size (`own_width × own_height`)
/// around `picture` (`drawingimageprovider.cpp` `frameAround`).
pub fn frame_around(picture: Rect, own_width: i32, own_height: i32) -> Rect {
    let (ow, oh) = (f64::from(own_width), f64::from(own_height));
    let k = qmin(1.0, qmin(ow / picture.w, oh / picture.h));
    let scene = Size::new(ow / k, oh / k);
    Rect::from_size(
        picture.center() - Point::new(scene.width / 2.0, scene.height / 2.0),
        scene,
    )
}

/// Returns true when the picture's border (the paper) over white has mean relative luminance
/// below `0.18` (`drawingimageprovider.cpp` `looksDark`).
pub fn looks_dark(pixels: &Pixels) -> bool {
    if pixels.is_null() {
        return false;
    }
    let straight = straight_rgba(pixels);
    let (w, h) = (pixels.width as usize, pixels.height as usize);
    let white = Rgba::new(255, 255, 255, 255);
    let mut sum = 0.0;
    let mut n = 0usize;
    let mut add = |x: usize, y: usize| {
        let off = (y * w + x) * 4;
        let seen = over(
            Rgba::new(
                i32::from(straight[off]),
                i32::from(straight[off + 1]),
                i32::from(straight[off + 2]),
                i32::from(straight[off + 3]),
            ),
            100,
            white,
        );
        sum += luminance(seen);
        n += 1;
    };
    for x in 0..w {
        add(x, 0);
        add(x, h - 1);
    }
    for y in 1..h.saturating_sub(1) {
        add(0, y);
        add(w - 1, y);
    }
    n > 0 && sum / (n as f64) < 0.18
}

/// Export file candidates next to an Obsidian Excalidraw `.md` drawing
/// (`picturesize.cpp` `drawingExportOf`).
pub fn drawing_export_candidates(path: &str) -> Vec<String> {
    if !ends_with_ignoring_case(path, ".md") {
        return Vec::new();
    }
    let without_md = &path[..path.len() - 3];
    let mut stems = vec![without_md];
    if ends_with_ignoring_case(without_md, ".excalidraw") {
        stems.push(&without_md[..without_md.len() - ".excalidraw".len()]);
    }
    let mut out = Vec::with_capacity(stems.len() * 2);
    for stem in stems {
        out.push(format!("{stem}.svg"));
        out.push(format!("{stem}.png"));
    }
    out
}

/// Inserts plugin embedded picture entries into `drawing.files` from resolved `(file_id, path)`
/// pairs (`drawingimageprovider.cpp` `addEmbeddedPictures`).
pub fn add_embedded_pictures<F>(
    drawing: &mut Drawing,
    embedded: &[(String, String)],
    mut read_file: F,
) where
    F: FnMut(&str) -> Option<Vec<u8>>,
{
    let mut taken = 0usize;
    for (file_id, path) in embedded {
        if taken >= MAX_EMBEDDED_PICTURES
            || file_id.is_empty()
            || drawing.files.contains_key(file_id)
            || !safe_absolute_path(path)
        {
            continue;
        }
        taken += 1;
        if let Some(bytes) = read_file(path)
            && let Some(entry) = embedded_file_entry(file_id, &bytes)
        {
            drawing.files.insert(file_id.as_str(), entry);
        }
    }
}

/// Inputs for [`plan_drawing_preview`].
#[derive(Debug, Clone)]
pub struct PreviewInput<'a> {
    pub bytes: &'a [u8],
    pub parsed: Option<DrawingFile>,
    pub app_dark: bool,
    pub requested_width: i32,
    pub requested_height: i32,
    /// Size declared on the root `<svg>` element when `bytes` is an SVG, if valid.
    pub own_svg_size: Option<(i32, i32)>,
    /// Bytes of a plugin `.svg` / `.png` export file beside a non-editable `.md` drawing.
    pub export_bytes: Option<&'a [u8]>,
}

/// How the host should render a drawing preview (`drawingimageprovider.cpp` `pictureOf`).
#[derive(Debug, Clone, PartialEq)]
pub enum PreviewPlan {
    /// Render with [`crate::render::plan_drawing_render`].
    RenderScene {
        drawing: Drawing,
        dark: bool,
        natural: (i32, i32),
        target: (i32, i32),
        frame: Rect,
    },
    /// Render the file's own SVG bytes through the host SVG renderer. When `dark` is true and
    /// `dark_svg_bytes` is `Some`, prefer it if the rendered picture is not already dark
    /// ([`looks_dark`]), falling back to [`crate::render::dark_image`].
    RenderOwnSvg {
        bytes: Vec<u8>,
        dark_svg_bytes: Option<Vec<u8>>,
        dark: bool,
    },
    /// Render a PNG export through the host raster decoder, applying [`crate::render::dark_image`]
    /// when `dark` is true and not already [`looks_dark`].
    RenderOwnPng { bytes: Vec<u8>, dark: bool },
    /// Not a renderable drawing or picture.
    None,
}

fn own_picture_plan(bytes: &[u8], dark: bool) -> PreviewPlan {
    if bytes.is_empty() {
        return PreviewPlan::None;
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return PreviewPlan::RenderOwnPng {
            bytes: bytes.to_vec(),
            dark,
        };
    }
    let dark_svg_bytes = if dark { dark_svg(bytes) } else { None };
    PreviewPlan::RenderOwnSvg {
        bytes: bytes.to_vec(),
        dark_svg_bytes,
        dark,
    }
}

/// Decides how a drawing file should be previewed (`drawingimageprovider.cpp` `pictureOf`).
pub fn plan_drawing_preview(input: PreviewInput<'_>) -> PreviewPlan {
    let parsed = input.parsed.or_else(|| read_drawing_file(input.bytes).ok());
    let svg_file = parsed.as_ref().is_none_or(|f| f.format == FileFormat::Svg);
    if let Some(file) = parsed {
        if editable(&file.drawing) {
            let rect = picture_rect(&file.drawing);
            let own = if svg_file {
                input.own_svg_size.filter(|&(w, h)| w > 0 && h > 0)
            } else {
                None
            };
            let (natural, frame) = match own {
                Some((w, h)) => ((w, h), frame_around(rect, w, h)),
                None => ((rect.w as i32, rect.h as i32), rect),
            };
            let Some(target) = fitted_preview_size(
                Size::new(f64::from(natural.0), f64::from(natural.1)),
                input.requested_width,
                input.requested_height,
            ) else {
                return PreviewPlan::None;
            };
            let dark = renders_dark(file.drawing.theme, input.app_dark);
            return PreviewPlan::RenderScene {
                drawing: file.drawing,
                dark,
                natural,
                target,
                frame,
            };
        }
        let dark = renders_dark(file.drawing.theme, input.app_dark);
        if !svg_file {
            if let Some(export_bytes) = input.export_bytes
                && !export_bytes.is_empty()
            {
                return own_picture_plan(export_bytes, dark);
            }
            let preview = preview_drawing(&file.drawing);
            let rect = picture_rect(&preview);
            let natural = (rect.w as i32, rect.h as i32);
            let Some(target) = fitted_preview_size(
                Size::new(f64::from(natural.0), f64::from(natural.1)),
                input.requested_width,
                input.requested_height,
            ) else {
                return PreviewPlan::None;
            };
            return PreviewPlan::RenderScene {
                drawing: preview,
                dark,
                natural,
                target,
                frame: rect,
            };
        }
        return own_picture_plan(input.bytes, dark);
    }
    own_picture_plan(input.bytes, input.app_dark)
}
