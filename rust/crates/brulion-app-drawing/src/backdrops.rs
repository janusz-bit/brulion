//! Drawing backdrop preparation and job management (`src/app/drawing/backdropimage.{h,cpp}`,
//! `backdrops.{h,cpp}`): raster sizing/re-encoding within [`MAX_BACKDROP_BYTES`], picture and PDF
//! page backdrop preparation over [`BackdropHost`], page range parsing/formatting/picking,
//! translated user-facing error texts and file-picker filters, and the cancellable per-page job
//! state machine.

use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

use brulion_drawing::backdrop::{
    BACKDROP_MAX_PIXELS, BACKDROP_MIN_PIXELS, BackdropImage, BackdropSource, MAX_BACKDROP_BYTES,
    MAX_PAGES_PER_INSERT, format_page_ranges, new_drawing_on_backdrop, parse_page_ranges,
};
use brulion_drawing::edit::random_edit_stamp;
use brulion_drawing::model::qt_trimmed;
use brulion_drawing::svgwrite::{SvgOptions, to_svg};
use brulion_qt::ends_with_ignoring_case;
use brulion_tr::tr;
use brulion_util::paths::PICTURE_EXTENSIONS;
use brulion_util::pictureheader::{PictureFormat, read_picture_header};
use brulion_util::pixels::{Pixels, encoded_png, fitted, flattened};

use crate::host::BackdropHost;
use crate::preview::pdf_page_url;

/// Largest source attachment file read when preparing a backdrop (`editorhost.h`
/// `MaxAttachmentBytes`: 200 MiB).
pub const MAX_ATTACHMENT_BYTES: usize = 200 * 1024 * 1024;

/// Failure codes emitted while preparing a backdrop (`backdropimage.h` `backdroperror`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BackdropError {
    /// Missing, unreadable, or larger than [`MAX_ATTACHMENT_BYTES`].
    Unreadable,
    /// Undecodable picture format, empty file, or invalid image.
    Format,
    /// Password-protected PDF.
    Locked,
    /// Unreadable PDF or page out of range.
    Pdf,
    /// Platform build has no PDF renderer.
    NoPdf,
}

impl BackdropError {
    pub const fn as_str(self) -> &'static str {
        match self {
            BackdropError::Unreadable => "unreadable",
            BackdropError::Format => "format",
            BackdropError::Locked => "locked",
            BackdropError::Pdf => "pdf",
            BackdropError::NoPdf => "noPdf",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "unreadable" => Some(BackdropError::Unreadable),
            "format" => Some(BackdropError::Format),
            "locked" => Some(BackdropError::Locked),
            "pdf" => Some(BackdropError::Pdf),
            "noPdf" => Some(BackdropError::NoPdf),
            _ => None,
        }
    }
}

/// A backdrop prepared from a vault picture or PDF page (`backdropimage.h` `PreparedBackdrop`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PreparedBackdrop {
    pub image: BackdropImage,
    pub source: BackdropSource,
    /// Source file name without its extension (used as the new drawing's title).
    pub name: String,
    /// `None` when prepared successfully.
    pub error: Option<BackdropError>,
    /// Populated by [`Self::into_drawing`] when `DrawingBackdrops::prepare(..., drawings = true)`.
    pub svg: Option<Vec<u8>>,
}

impl PreparedBackdrop {
    pub fn error_code(&self) -> &'static str {
        self.error.map_or("", BackdropError::as_str)
    }

    /// Converts a prepared backdrop into a new drawing SVG (`backdropimage.h` `toDrawingVariant`),
    /// dropping `image.bytes` once embedded in `svg`.
    pub fn into_drawing(mut self, now_ms: i64) -> Self {
        if self.error.is_some() {
            return self;
        }
        let stamp = random_edit_stamp(now_ms);
        match new_drawing_on_backdrop(&self.image, &self.source, &stamp) {
            Some(drawing) => {
                self.svg = Some(to_svg(&drawing, &SvgOptions::default()));
                self.image.bytes.clear();
            }
            None => {
                self.error = Some(BackdropError::Format);
            }
        }
        self
    }
}

/// Extracts the base display name of a vault path (`QFileInfo::completeBaseName().trimmed()`,
/// falling back to `fileName()`).
pub fn backdrop_name_of(vault_path: &str) -> String {
    let trimmed_path = vault_path.trim_end_matches(['/', '\\']);
    let file_name = trimmed_path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(trimmed_path);
    let stem = match file_name.rfind('.') {
        Some(dot) => &file_name[..dot],
        None => file_name,
    };
    let trimmed = qt_trimmed(stem);
    if trimmed.is_empty() {
        file_name.to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn blank_prepared(vault_path: &str, page: i32) -> PreparedBackdrop {
    PreparedBackdrop {
        image: BackdropImage::default(),
        source: BackdropSource {
            path: vault_path.to_owned(),
            page,
        },
        name: backdrop_name_of(vault_path),
        error: None,
        svg: None,
    }
}

fn failed_prepared(vault_path: &str, page: i32, error: BackdropError) -> PreparedBackdrop {
    let mut out = blank_prepared(vault_path, page);
    out.error = Some(error);
    out
}

fn see_through(pixels: &Pixels) -> bool {
    pixels.rgba.as_chunks::<4>().0.iter().any(|p| p[3] != 255)
}

fn smaller_encoding(
    pixels: &Pixels,
    alpha: bool,
    encode_jpeg: &dyn Fn(&Pixels, u8) -> Option<Vec<u8>>,
) -> BackdropImage {
    let mut out = BackdropImage {
        bytes: encoded_png(pixels),
        mime_type: "image/png".to_owned(),
        width: pixels.width as i32,
        height: pixels.height as i32,
    };
    if !alpha
        && let Some(jpeg) = encode_jpeg(pixels, 85)
        && !jpeg.is_empty()
        && (out.bytes.is_empty() || jpeg.len() < out.bytes.len())
    {
        out.bytes = jpeg;
        out.mime_type = "image/jpeg".to_owned();
    }
    out
}

/// Encodes `source` into a [`BackdropImage`] within [`BACKDROP_MAX_PIXELS`] a side and
/// [`MAX_BACKDROP_BYTES`] (`backdropimage.h` `encodeBackdrop`).
///
/// PNG and JPEG (quality 85, via `encode_jpeg`) are compared for opaque images and the smaller
/// kept; transparent images stay PNG unless still over [`MAX_BACKDROP_BYTES`] after shrinking to
/// [`BACKDROP_MIN_PIXELS`], in which case they are flattened over white as JPEG.
pub fn encode_backdrop(
    source: &Pixels,
    encode_jpeg: impl Fn(&Pixels, u8) -> Option<Vec<u8>>,
) -> BackdropImage {
    if source.is_null() {
        return BackdropImage::default();
    }
    let max_side = BACKDROP_MAX_PIXELS as u32;
    let min_side = BACKDROP_MIN_PIXELS as u32;
    let mut image = if source.width.max(source.height) > max_side {
        fitted(source, max_side)
    } else {
        source.clone()
    };
    let alpha = see_through(&image);
    let mut out = smaller_encoding(&image, alpha, &encode_jpeg);
    while out.bytes.len() > MAX_BACKDROP_BYTES && image.width.max(image.height) > min_side {
        let long_side = image.width.max(image.height);
        let side = min_side.max((f64::from(long_side) * 0.75) as u32);
        image = fitted(&image, side);
        out = smaller_encoding(&image, alpha, &encode_jpeg);
    }
    if out.bytes.len() > MAX_BACKDROP_BYTES && alpha {
        let flat = flattened(&image, 255, 255, 255);
        out = smaller_encoding(&flat, false, &encode_jpeg);
    }
    if out.bytes.is_empty() || out.bytes.len() > MAX_BACKDROP_BYTES {
        return BackdropImage::default();
    }
    out
}

fn looks_like_svg(bytes: &[u8]) -> bool {
    let trimmed = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let start = trimmed
        .iter()
        .position(|&b| !matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
        .unwrap_or(trimmed.len());
    let rest = &trimmed[start..];
    rest.starts_with(b"<svg") || rest.starts_with(b"<?xml")
}

/// Prepares a picture file as a backdrop (`backdropimage.h` `prepareBackdropPicture`).
///
/// Upright PNG and JPEG files already within [`MAX_BACKDROP_BYTES`] and [`BACKDROP_MAX_PIXELS`]
/// keep their original encoded bytes without re-encoding.
pub fn prepare_backdrop_picture(
    host: &dyn BackdropHost,
    absolute_file: &str,
    vault_path: &str,
) -> PreparedBackdrop {
    let Some(bytes) = host.read_file(absolute_file, MAX_ATTACHMENT_BYTES) else {
        return failed_prepared(vault_path, 0, BackdropError::Unreadable);
    };
    if bytes.is_empty() {
        return failed_prepared(vault_path, 0, BackdropError::Format);
    }
    let mut out = blank_prepared(vault_path, 0);
    let is_svg = ends_with_ignoring_case(absolute_file, ".svg")
        || ends_with_ignoring_case(absolute_file, ".svgz")
        || looks_like_svg(&bytes);
    let pixels = if is_svg {
        let Some(rendered) = host.rasterize_svg(&bytes, BACKDROP_MAX_PIXELS as u32) else {
            return failed_prepared(vault_path, 0, BackdropError::Format);
        };
        rendered
    } else {
        let header = read_picture_header(&bytes);
        let max_side = BACKDROP_MAX_PIXELS as u32;
        let keepable = matches!(header.format, PictureFormat::Png | PictureFormat::Jpeg)
            && bytes.len() <= MAX_BACKDROP_BYTES
            && header.is_valid()
            && header.width <= max_side
            && header.height <= max_side
            && header.orientation == 1;
        if keepable {
            out.image = BackdropImage {
                bytes,
                mime_type: if header.format == PictureFormat::Png {
                    "image/png".to_owned()
                } else {
                    "image/jpeg".to_owned()
                },
                width: header.width as i32,
                height: header.height as i32,
            };
            return out;
        }
        let Some(decoded) = host.decode_raster(&bytes, Some(max_side)) else {
            return failed_prepared(vault_path, 0, BackdropError::Format);
        };
        decoded
    };
    out.image = encode_backdrop(&pixels, |px, q| host.encode_jpeg(px, q));
    if out.image.bytes.is_empty() {
        return failed_prepared(vault_path, 0, BackdropError::Format);
    }
    out
}

/// Prepares 1-based PDF `page` as a backdrop (`backdropimage.h` `prepareBackdropPdfPage`).
pub fn prepare_backdrop_pdf_page(
    host: &dyn BackdropHost,
    absolute_file: &str,
    vault_path: &str,
    page: i32,
) -> PreparedBackdrop {
    if !host.pdf_available() {
        return failed_prepared(vault_path, page, BackdropError::NoPdf);
    }
    if !host.file_metadata(absolute_file).is_some_and(|m| m.is_file) {
        return failed_prepared(vault_path, page, BackdropError::Unreadable);
    }
    let Some(rendered) = host.render_pdf_page(absolute_file, page, BACKDROP_MAX_PIXELS as u32)
    else {
        let err = if host.pdf_info(absolute_file).locked {
            BackdropError::Locked
        } else {
            BackdropError::Pdf
        };
        return failed_prepared(vault_path, page, err);
    };
    let mut out = blank_prepared(vault_path, page);
    out.image = encode_backdrop(&rendered, |px, q| host.encode_jpeg(px, q));
    if out.image.bytes.is_empty() {
        return failed_prepared(vault_path, page, BackdropError::Pdf);
    }
    out
}

/// Result of [`DrawingBackdrops::pdf_info`] (`backdrops.h` `pdfInfo`).
#[derive(Debug, Clone, PartialEq)]
pub struct PdfInfoResult {
    pub pages: i32,
    pub error: String,
    pub locked: bool,
    pub width: f64,
    pub height: f64,
}

/// Events emitted by [`DrawingBackdrops`] (replacing its Qt signals).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackdropEvent {
    Progress {
        job: i32,
        done: usize,
        total: usize,
    },
    Finished {
        job: i32,
        items: Vec<PreparedBackdrop>,
        cancelled: bool,
    },
    Picked {
        pick: i32,
        path: String,
    },
    PickFailed {
        pick: i32,
        name: String,
    },
}

/// One unit of work returned by [`DrawingBackdrops::next_step`] so a host can run
/// [`prepare_backdrop_picture`] or [`prepare_backdrop_pdf_page`] on a worker thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackdropWorkItem {
    pub job_id: i32,
    pub vault_path: String,
    pub absolute_file: String,
    /// `0` for a picture, `>= 1` for a 1-based PDF page.
    pub page: i32,
    pub drawings: bool,
    pub now_ms: i64,
}

impl BackdropWorkItem {
    /// Executes this work item against `host` (suitable for running off the main thread when
    /// `host` is `Send + Sync`).
    pub fn execute(&self, host: &dyn BackdropHost) -> PreparedBackdrop {
        if self.absolute_file.is_empty() {
            return failed_prepared(&self.vault_path, self.page, BackdropError::Unreadable);
        }
        let prepared = if self.page == 0 {
            prepare_backdrop_picture(host, &self.absolute_file, &self.vault_path)
        } else {
            prepare_backdrop_pdf_page(host, &self.absolute_file, &self.vault_path, self.page)
        };
        if self.drawings {
            prepared.into_drawing(self.now_ms)
        } else {
            prepared
        }
    }
}

#[derive(Debug, Clone)]
struct BackdropJob {
    id: i32,
    vault_path: String,
    absolute_file: String,
    pages: Vec<i32>,
    drawings: bool,
    now_ms: i64,
    next: usize,
    items: Vec<PreparedBackdrop>,
    cancelled: bool,
}

fn picture_patterns() -> Vec<String> {
    PICTURE_EXTENSIONS
        .iter()
        .map(|ext| format!("*{ext}"))
        .collect()
}

/// Backdrop controller (`src/app/drawing/backdrops.{h,cpp}` `DrawingBackdrops`).
pub struct DrawingBackdrops {
    host: Rc<dyn BackdropHost>,
    jobs: HashMap<i32, BackdropJob>,
    last_job: i32,
    last_pick: i32,
    browser_pick_supported: bool,
    events: Vec<BackdropEvent>,
}

impl fmt::Debug for DrawingBackdrops {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DrawingBackdrops")
            .field("active_jobs", &self.jobs.len())
            .field("last_job", &self.last_job)
            .field("browser_pick_supported", &self.browser_pick_supported)
            .finish()
    }
}

impl DrawingBackdrops {
    pub fn new(host: Rc<dyn BackdropHost>) -> Self {
        DrawingBackdrops {
            host,
            jobs: HashMap::new(),
            last_job: 0,
            last_pick: 0,
            browser_pick_supported: false,
            events: Vec::new(),
        }
    }

    pub fn set_browser_pick_supported(&mut self, supported: bool) {
        self.browser_pick_supported = supported;
    }

    pub fn take_events(&mut self) -> Vec<BackdropEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn pdf_available(&self) -> bool {
        self.host.pdf_available()
    }

    pub fn name_filters(&self) -> Vec<String> {
        let mut pictures = picture_patterns();
        if !self.pdf_available() {
            let joined = pictures.join(" ");
            return vec![
                tr!(
                    "brulion::drawingview::DrawingBackdrops",
                    "Pictures (%1)",
                    joined
                ),
                tr!("brulion::drawingview::DrawingBackdrops", "All files (*)"),
            ];
        }
        pictures.push("*.pdf".to_owned());
        let joined = pictures.join(" ");
        vec![
            tr!(
                "brulion::drawingview::DrawingBackdrops",
                "Pictures and PDF (%1)",
                joined
            ),
            tr!("brulion::drawingview::DrawingBackdrops", "PDF (*.pdf)"),
            tr!("brulion::drawingview::DrawingBackdrops", "All files (*)"),
        ]
    }

    pub fn is_pdf(&self, vault_path: &str) -> bool {
        ends_with_ignoring_case(vault_path, ".pdf")
    }

    pub fn pdf_info(&self, vault_path: &str) -> PdfInfoResult {
        if !self.pdf_available() {
            return PdfInfoResult {
                pages: -1,
                error: self.error_text(BackdropError::NoPdf.as_str()),
                locked: false,
                width: 0.0,
                height: 0.0,
            };
        }
        let file = self.host.resolve_path(vault_path).unwrap_or_default();
        if file.is_empty()
            || !self
                .host
                .file_metadata(&file)
                .is_some_and(|meta| meta.is_file)
        {
            return PdfInfoResult {
                pages: -1,
                error: self.error_text(BackdropError::Unreadable.as_str()),
                locked: false,
                width: 0.0,
                height: 0.0,
            };
        }
        let info = self.host.pdf_info(&file);
        let error = if info.locked {
            self.error_text(BackdropError::Locked.as_str())
        } else if info.pages <= 0 {
            self.error_text(BackdropError::Pdf.as_str())
        } else {
            String::new()
        };
        let first = if info.pages > 0 {
            info.first_page_points
                .filter(|s| !s.is_empty() && s.width.is_finite() && s.height.is_finite())
        } else {
            None
        };
        PdfInfoResult {
            pages: info.pages,
            error,
            locked: info.locked,
            width: first.map_or(0.0, |s| s.width),
            height: first.map_or(0.0, |s| s.height),
        }
    }

    pub fn page_url(&self, vault_path: &str, page: i32) -> String {
        if !self.pdf_available() {
            return String::new();
        }
        let Some(file) = self.host.resolve_path(vault_path) else {
            return String::new();
        };
        if file.is_empty() {
            return String::new();
        }
        let Some(meta) = self.host.file_metadata(&file) else {
            return String::new();
        };
        if !meta.is_file {
            return String::new();
        }
        let version = format!("{}-{}", meta.modified_ms, meta.size);
        pdf_page_url(&file, page, &version)
    }

    pub fn error_text(&self, code: &str) -> String {
        match BackdropError::from_code(code) {
            Some(BackdropError::Unreadable) => {
                tr!(
                    "brulion::drawingview::DrawingBackdrops",
                    "The file cannot be read."
                )
            }
            Some(BackdropError::Format) => tr!(
                "brulion::drawingview::DrawingBackdrops",
                "This picture's format cannot be shown on this device."
            ),
            Some(BackdropError::Locked) => tr!(
                "brulion::drawingview::DrawingBackdrops",
                "This PDF is protected with a password: Brulion cannot open it."
            ),
            Some(BackdropError::Pdf) => {
                tr!(
                    "brulion::drawingview::DrawingBackdrops",
                    "This PDF cannot be read."
                )
            }
            Some(BackdropError::NoPdf) => tr!(
                "brulion::drawingview::DrawingBackdrops",
                "PDF pages cannot be drawn here: choose a picture."
            ),
            None => {
                if code.is_empty() {
                    String::new()
                } else {
                    tr!(
                        "brulion::drawingview::DrawingBackdrops",
                        "The backdrop could not be made."
                    )
                }
            }
        }
    }

    /// Parses typed page ranges with limit `MAX_PAGES_PER_INSERT + 1` so callers can detect
    /// overflow (`DrawingBackdrops::parsePages`).
    pub fn parse_pages(&self, text: &str, count: i32) -> Vec<i32> {
        parse_page_ranges(text, count, MAX_PAGES_PER_INSERT + 1)
    }

    pub fn format_pages(&self, pages: &[i32]) -> String {
        format_page_ranges(pages)
    }

    pub fn sorted_pages(&self, pages: &[i32]) -> Vec<i32> {
        let mut out = pages.to_vec();
        out.sort();
        out
    }

    pub fn toggled_page(&self, pages: &[i32], page: i32) -> Vec<i32> {
        let mut out = pages.to_vec();
        if let Some(pos) = out.iter().position(|&p| p == page) {
            out.remove(pos);
        } else {
            out.push(page);
        }
        self.sorted_pages(&out)
    }

    pub fn all_pages(&self, count: i32) -> Vec<i32> {
        if count <= 0 {
            return Vec::new();
        }
        (1..=count).collect()
    }

    /// Queues a backdrop preparation job and returns its id (`> 0`). The job makes progress when
    /// driven via [`Self::next_step`] / [`Self::complete_step`] or [`Self::step_job`] /
    /// [`Self::run_job`], matching C++'s deferred queued start so [`Self::cancel`] can be called
    /// immediately with the returned id.
    pub fn prepare(&mut self, vault_path: &str, pages: &[i32], drawings: bool) -> i32 {
        self.last_job += 1;
        let id = self.last_job;
        let mut unique_pages = Vec::new();
        for &page in pages {
            if page >= 1
                && !unique_pages.contains(&page)
                && unique_pages.len() < MAX_PAGES_PER_INSERT as usize
            {
                unique_pages.push(page);
            }
        }
        if unique_pages.is_empty() {
            unique_pages.push(0);
        }
        let job = BackdropJob {
            id,
            vault_path: vault_path.to_owned(),
            absolute_file: self.host.resolve_path(vault_path).unwrap_or_default(),
            pages: unique_pages,
            drawings,
            now_ms: self.host.now_ms(),
            next: 0,
            items: Vec::new(),
            cancelled: false,
        };
        self.jobs.insert(id, job);
        id
    }

    pub fn cancel(&mut self, job_id: i32) {
        if let Some(job) = self.jobs.get_mut(&job_id) {
            job.cancelled = true;
        }
    }

    pub fn has_pending_jobs(&self) -> bool {
        !self.jobs.is_empty()
    }

    pub fn pending_job_ids(&self) -> Vec<i32> {
        let mut ids: Vec<i32> = self.jobs.keys().copied().collect();
        ids.sort_unstable();
        ids
    }

    /// Returns the next unit of work for `job_id`, or finishes the job (emitting
    /// [`BackdropEvent::Finished`]) if it was cancelled or has no more pages left.
    pub fn next_step(&mut self, job_id: i32) -> Option<BackdropWorkItem> {
        let (cancelled, done) = {
            let job = self.jobs.get(&job_id)?;
            (job.cancelled, job.next >= job.pages.len())
        };
        if cancelled || done {
            if let Some(job) = self.jobs.remove(&job_id) {
                self.events.push(BackdropEvent::Finished {
                    job: job.id,
                    items: job.items,
                    cancelled,
                });
            }
            return None;
        }
        let job = self.jobs.get(&job_id)?;
        Some(BackdropWorkItem {
            job_id: job.id,
            vault_path: job.vault_path.clone(),
            absolute_file: job.absolute_file.clone(),
            page: job.pages[job.next],
            drawings: job.drawings,
            now_ms: job.now_ms,
        })
    }

    /// Delivers the finished [`PreparedBackdrop`] for one step of `job_id`, emitting
    /// [`BackdropEvent::Progress`] and (if cancelled or complete) [`BackdropEvent::Finished`].
    pub fn complete_step(&mut self, job_id: i32, item: PreparedBackdrop) {
        let Some(job) = self.jobs.get_mut(&job_id) else {
            return;
        };
        job.items.push(item);
        job.next += 1;
        let done = job.next;
        let total = job.pages.len();
        let finished_now = job.cancelled || job.next >= total;
        let cancelled = job.cancelled;
        self.events.push(BackdropEvent::Progress {
            job: job_id,
            done,
            total,
        });
        if finished_now && let Some(job) = self.jobs.remove(&job_id) {
            self.events.push(BackdropEvent::Finished {
                job: job.id,
                items: job.items,
                cancelled,
            });
        }
    }

    /// Executes one step of `job_id` synchronously against the host. Returns `true` if the job
    /// still has remaining work.
    pub fn step_job(&mut self, job_id: i32) -> bool {
        let Some(work) = self.next_step(job_id) else {
            return false;
        };
        let item = work.execute(self.host.as_ref());
        self.complete_step(job_id, item);
        self.jobs.contains_key(&job_id)
    }

    /// Runs `job_id` to completion (or cancellation) synchronously against the host.
    pub fn run_job(&mut self, job_id: i32) {
        while self.step_job(job_id) {}
    }

    /// Runs all pending jobs to completion in ascending job-id order.
    pub fn run_all_jobs(&mut self) {
        for id in self.pending_job_ids() {
            self.run_job(id);
        }
    }

    /// Starts a browser picture pick (`DrawingBackdrops::pickInBrowser`): returns `> 0` when
    /// browser picking is supported, `0` elsewhere.
    pub fn pick_in_browser(&mut self) -> i32 {
        if !self.browser_pick_supported {
            return 0;
        }
        self.last_pick += 1;
        self.last_pick
    }

    /// Delivers the result of a browser file pick (pass `None` when cancelled by the user).
    pub fn complete_browser_pick(&mut self, pick: i32, file: Option<(&str, &[u8])>) {
        let Some((name, bytes)) = file else {
            return;
        };
        if !bytes.is_empty()
            && let Some(path) = self.host.import_attachment(name, bytes)
            && !path.is_empty()
        {
            self.events.push(BackdropEvent::Picked { pick, path });
        } else {
            self.events.push(BackdropEvent::PickFailed {
                pick,
                name: name.to_owned(),
            });
        }
    }
}
