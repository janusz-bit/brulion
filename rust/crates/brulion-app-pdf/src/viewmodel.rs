//! PDF viewer state machine and visible-pages list model (`src/app/pdf/pdfviewmodel.{h,cpp}`).
//!
//! Manages document opening (off-thread via [`ViewJob`]), exact layout ([`PdfPageLayout`]),
//! incremental visible-page rows ([`PdfVisiblePages`]), zoom anchoring, 40%-height current-page
//! tracking and pinning, memory-capped base pictures and settled high-resolution detail tiles,
//! case-/diacritics-insensitive full-document search with OCR fallback, text selection and copy,
//! table of contents (outline), viewport-scoped links, two-up spread mode, and in-memory
//! password unlocking.
//!
//! No Qt, no threads, no timers, and no direct file-system or clipboard access (docs/RUST.md R7):
//! * Signals are returned as [`ViewModelEvent`]s via [`PdfViewModel::take_events`] and
//!   [`VisiblePagesEvent`]s via [`PdfViewModel::take_visible_page_events`].
//! * Timers and queued calls are explicit state driven by the host:
//!   [`PdfViewModel::reload_queued`] / [`PdfViewModel::run_queued`],
//!   [`PdfViewModel::settle_timer_active`] / [`PdfViewModel::fire_settle_timer`],
//!   [`PdfViewModel::search_timer_active`] / [`PdfViewModel::fire_search_timer`].
//! * Background work is emitted as [`ViewJob`]s ([`PdfViewModel::take_jobs`]) that run on any
//!   worker thread with [`ViewJob::run`] and feed back via [`PdfViewModel::apply_job_result`].

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use brulion_qt::geom::{Point, Rect, Size, fuzzy_compare, qmax, qmin};
use brulion_qt::{number_f, percent_encoded};
use brulion_tr::tr;
use brulion_util::unicode::is_letter_or_number;

use crate::backend::{
    MAX_PDF_HITS_PER_PAGE, PdfHost, PdfInfo, PdfLink, PdfOutlineItem, PdfReader, PdfTextSelection,
    rect_intersected,
};
use crate::layout::{Anchor, PdfPageLayout};
use crate::pool::{PdfReaderPool, RenderPriority};
use crate::search::{find_pdf_text, pdf_range_rects_for_text, pdf_word_at};

/// Document loading state (`PdfViewModel::Status`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Status {
    #[default]
    Loading,
    Ready,
    Failed,
    Unsupported,
}

/// Roles exposed by [`PdfVisiblePages`] (`PdfVisiblePages::Role`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VisiblePageRole {
    Page,
    X,
    Y,
    Width,
    Height,
    BaseWidth,
    BaseHeight,
    Failed,
    DetailUrl,
    DetailBox,
}

/// Snapshot of every role for one row of [`PdfVisiblePages`].
#[derive(Debug, Clone, PartialEq)]
pub struct VisiblePageRow {
    /// 1-based page number.
    pub page: i32,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub base_width: f64,
    pub base_height: f64,
    pub failed: bool,
    pub detail_url: String,
    pub detail_box: Rect,
}

/// Incremental list-model events emitted by [`PdfVisiblePages`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VisiblePagesEvent {
    RowsInserted {
        first: usize,
        last: usize,
    },
    RowsRemoved {
        first: usize,
        last: usize,
    },
    DataChanged {
        first: usize,
        last: usize,
        roles: Vec<VisiblePageRole>,
    },
}

/// Visible-page range list model (`brulion::pdfview::PdfVisiblePages`).
///
/// Updates rows at the edges when the new range overlaps the previous range so delegates and
/// cached textures stay alive while scrolling.
#[derive(Debug, Default, Clone)]
pub struct PdfVisiblePages {
    first: Option<usize>,
    last: Option<usize>,
    events: Vec<VisiblePagesEvent>,
}

impl PdfVisiblePages {
    pub const ROLE_NAMES: &'static [(VisiblePageRole, &'static str)] = &[
        (VisiblePageRole::Page, "page"),
        (VisiblePageRole::X, "pageX"),
        (VisiblePageRole::Y, "pageY"),
        (VisiblePageRole::Width, "pageWidth"),
        (VisiblePageRole::Height, "pageHeight"),
        (VisiblePageRole::BaseWidth, "baseWidth"),
        (VisiblePageRole::BaseHeight, "baseHeight"),
        (VisiblePageRole::Failed, "failed"),
        (VisiblePageRole::DetailUrl, "detailUrl"),
        (VisiblePageRole::DetailBox, "detailBox"),
    ];

    pub fn row_count(&self) -> usize {
        match (self.first, self.last) {
            (Some(f), Some(l)) if l >= f => l - f + 1,
            _ => 0,
        }
    }

    /// First 0-based page index currently in the model, or `None` when empty.
    pub fn first(&self) -> Option<usize> {
        self.first
    }

    /// Last 0-based page index (inclusive) currently in the model, or `None` when empty.
    pub fn last(&self) -> Option<usize> {
        self.last
    }

    /// 0-based page index represented by `row`, or `None` when out of range.
    pub fn page_index_at_row(&self, row: usize) -> Option<usize> {
        let (Some(f), Some(l)) = (self.first, self.last) else {
            return None;
        };
        let idx = f.checked_add(row)?;
        (idx <= l).then_some(idx)
    }

    pub fn role_names() -> &'static [(VisiblePageRole, &'static str)] {
        Self::ROLE_NAMES
    }

    pub fn take_events(&mut self) -> Vec<VisiblePagesEvent> {
        std::mem::take(&mut self.events)
    }

    pub(crate) fn reset(&mut self) {
        self.set_range(None);
    }

    pub(crate) fn set_range(&mut self, range: Option<(usize, usize)>) {
        let Some((first, last)) = range.filter(|&(f, l)| l >= f) else {
            if let (Some(old_f), Some(old_l)) = (self.first, self.last) {
                self.first = None;
                self.last = None;
                self.events.push(VisiblePagesEvent::RowsRemoved {
                    first: 0,
                    last: old_l - old_f,
                });
            }
            return;
        };

        let (Some(mut cur_f), Some(mut cur_l)) = (self.first, self.last) else {
            self.first = Some(first);
            self.last = Some(last);
            self.events.push(VisiblePagesEvent::RowsInserted {
                first: 0,
                last: last - first,
            });
            return;
        };

        if last < cur_f || first > cur_l {
            self.reset();
            self.first = Some(first);
            self.last = Some(last);
            self.events.push(VisiblePagesEvent::RowsInserted {
                first: 0,
                last: last - first,
            });
            return;
        }

        if first > cur_f {
            self.events.push(VisiblePagesEvent::RowsRemoved {
                first: 0,
                last: first - cur_f - 1,
            });
            cur_f = first;
            self.first = Some(cur_f);
        }
        if last < cur_l {
            self.events.push(VisiblePagesEvent::RowsRemoved {
                first: last - cur_f + 1,
                last: cur_l - cur_f,
            });
            cur_l = last;
            self.last = Some(cur_l);
        }
        if first < cur_f {
            self.events.push(VisiblePagesEvent::RowsInserted {
                first: 0,
                last: cur_f - first - 1,
            });
            cur_f = first;
            self.first = Some(cur_f);
        }
        if last > cur_l {
            self.events.push(VisiblePagesEvent::RowsInserted {
                first: cur_l - cur_f + 1,
                last: last - cur_f,
            });
            self.last = Some(last);
        }
    }

    pub(crate) fn geometry_changed(&mut self) {
        if let (Some(f), Some(l)) = (self.first, self.last) {
            self.events.push(VisiblePagesEvent::DataChanged {
                first: 0,
                last: l - f,
                roles: vec![
                    VisiblePageRole::X,
                    VisiblePageRole::Y,
                    VisiblePageRole::Width,
                    VisiblePageRole::Height,
                    VisiblePageRole::BaseWidth,
                    VisiblePageRole::BaseHeight,
                    VisiblePageRole::DetailUrl,
                    VisiblePageRole::DetailBox,
                ],
            });
        }
    }

    pub(crate) fn details_changed(&mut self) {
        if let (Some(f), Some(l)) = (self.first, self.last) {
            self.events.push(VisiblePagesEvent::DataChanged {
                first: 0,
                last: l - f,
                roles: vec![VisiblePageRole::DetailUrl, VisiblePageRole::DetailBox],
            });
        }
    }

    pub(crate) fn page_changed(&mut self, index: usize) {
        if let (Some(f), Some(l)) = (self.first, self.last)
            && index >= f
            && index <= l
        {
            let row = index - f;
            self.events.push(VisiblePagesEvent::DataChanged {
                first: row,
                last: row,
                roles: vec![VisiblePageRole::Failed],
            });
        }
    }
}

/// Events emitted by [`PdfViewModel`] (replaces its Qt signals).
#[derive(Debug, Clone, PartialEq)]
pub enum ViewModelEvent {
    SourceChanged,
    GeometryInputChanged,
    StatusChanged,
    LayoutChanged,
    CurrentPageChanged,
    DetailChanged,
    SearchAvailableChanged,
    SearchChanged,
    SpreadChanged,
    SelectionAvailableChanged,
    SelectionChanged,
    SelectionPageRectChanged,
    OutlineChanged,
    LinksChanged,
    MoveViewport { x: f64, y: f64 },
}

/// High-resolution detail tile for a zoomed-in page (`PdfViewModel::detail`).
#[derive(Debug, Clone, PartialEq)]
pub struct DetailTile {
    pub url: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub rect: Rect,
}

/// Search match rectangle in page-normalized coordinates (`PdfViewModel::hitRects`).
#[derive(Debug, Clone, PartialEq)]
pub struct HitRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub rect: Rect,
    pub current: bool,
}

/// Selection rectangle in page-normalized coordinates (`PdfViewModel::selectionRects`).
#[derive(Debug, Clone, PartialEq)]
pub struct SelectionRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub rect: Rect,
}

/// Table-of-contents entry exposed by [`PdfViewModel::outline`].
#[derive(Debug, Clone, PartialEq)]
pub struct OutlineEntry {
    pub title: String,
    pub level: i32,
    /// 1-based page within laid-out pages, or `0` when the entry has no destination.
    pub page: i32,
    /// Fraction from the top of `page`, or `-1.0` when unspecified or `page == 0`.
    pub top: f64,
}

/// Clickable link on a page exposed by [`PdfViewModel::link_rects`].
#[derive(Debug, Clone, PartialEq)]
pub struct LinkEntry {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub rect: Rect,
    /// External URL (empty string for internal page links).
    pub url: String,
    /// 1-based target page (0 for external links).
    pub page: i32,
    /// Target vertical fraction on `page`, or `-1.0`.
    pub top: f64,
}

/// OCR text and per-UTF-16-unit normalized boxes for a scanned page (`PdfViewModel::OcrText`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OcrText {
    pub text: String,
    /// One box per UTF-16 code unit of `text` in fractions of the page (as returned by
    /// [`brulion_attachments::ocr_char_boxes`]).
    pub boxes: Vec<Rect>,
}

/// Callback supplying cached OCR text for `(file, version, page)` during search.
pub type OcrLookup = Arc<dyn Fn(&str, &str, i32) -> Option<OcrText> + Send + Sync>;

#[derive(Debug, Clone, PartialEq)]
struct Hit {
    page: i32,
    start: usize,
    rects: Vec<Rect>,
}

#[derive(Debug, Clone)]
struct Source {
    file: String,
    version: String,
    password: String,
}

#[derive(Debug, Clone)]
enum SelectRequest {
    Range { page: i32, from: Point, to: Point },
    Word { page: i32, at: Point },
    All { page: i32 },
}

enum ViewJobKind {
    Open {
        generation: i32,
        source: Source,
        cancel: Arc<AtomicBool>,
    },
    ReadSizes {
        generation: i32,
        source: Source,
        from: i32,
        laid: i32,
        cancel: Arc<AtomicBool>,
    },
    Search {
        job: i32,
        source: Source,
        query: String,
        count: i32,
        start: i32,
        cancel: Arc<AtomicBool>,
        ocr: Option<OcrLookup>,
    },
    Select {
        job: i32,
        source: Source,
        request: SelectRequest,
        latest: Arc<AtomicI32>,
    },
    LoadOutline {
        generation: i32,
        source: Source,
        laid: i32,
        cancel: Arc<AtomicBool>,
    },
    LoadLinks {
        generation: i32,
        source: Source,
        laid: i32,
        wanted: Vec<i32>,
        cancel: Arc<AtomicBool>,
    },
}

/// A background job emitted by [`PdfViewModel`] to be executed on the host's worker pool.
pub struct ViewJob {
    priority: RenderPriority,
    kind: ViewJobKind,
}

impl fmt::Debug for ViewJob {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match &self.kind {
            ViewJobKind::Open { .. } => "Open",
            ViewJobKind::ReadSizes { .. } => "ReadSizes",
            ViewJobKind::Search { .. } => "Search",
            ViewJobKind::Select { .. } => "Select",
            ViewJobKind::LoadOutline { .. } => "LoadOutline",
            ViewJobKind::LoadLinks { .. } => "LoadLinks",
        };
        f.debug_struct("ViewJob")
            .field("priority", &self.priority)
            .field("kind", &name)
            .finish()
    }
}

/// Result delivered back to [`PdfViewModel::apply_job_result`] on the UI thread.
#[derive(Debug, Clone)]
pub struct ViewJobResult {
    kind: ViewJobResultKind,
}

#[derive(Debug, Clone)]
enum ViewJobResultKind {
    Opened {
        generation: i32,
        count: i32,
        first: Size,
        file: String,
        password: String,
    },
    OpenFailed {
        generation: i32,
        info: PdfInfo,
        password: String,
    },
    Sizes {
        generation: i32,
        from: i32,
        laid: i32,
        sizes: Vec<Size>,
    },
    SearchBatch {
        job: i32,
        hits: Vec<Hit>,
        searched: i32,
        saw_text: bool,
        done: bool,
        capped: bool,
    },
    Selection {
        job: i32,
        page: i32,
        text: String,
        rects: Vec<Rect>,
    },
    Outline {
        generation: i32,
        entries: Vec<OutlineEntry>,
    },
    Links {
        generation: i32,
        page: i32,
        links: Vec<LinkEntry>,
    },
}

fn fraction_of(r: Rect, points: Size) -> Rect {
    Rect::new(
        r.x / points.width,
        r.y / points.height,
        r.w / points.width,
        r.h / points.height,
    )
}

fn letters_in(text: &str) -> usize {
    text.chars().filter(|&c| is_letter_or_number(c)).count()
}

fn run_select(
    reader: &mut (dyn PdfReader + Send),
    points: Size,
    req: &SelectRequest,
) -> PdfTextSelection {
    match *req {
        SelectRequest::Range { page, from, to } => reader.select_text(
            page,
            Point::new(from.x * points.width, from.y * points.height),
            Point::new(to.x * points.width, to.y * points.height),
        ),
        SelectRequest::Word { page, at } => {
            let p = Point::new(at.x * points.width, at.y * points.height);
            let mut near = PdfTextSelection::default();
            for d in [3.0, 8.0, 16.0] {
                near = reader.select_text(page, p - Point::new(d, 0.0), p + Point::new(d, 0.0));
                if !near.is_empty() {
                    break;
                }
            }
            if near.is_empty() {
                return near;
            }
            let start = near.start.unwrap_or(0);
            let mid = start + near.length.saturating_sub(1) / 2;
            let text = reader.page_text(page);
            let word = pdf_word_at(&text, mid);
            if word.is_empty() {
                near
            } else {
                reader.select_range(page, word.start, word.length)
            }
        }
        SelectRequest::All { page } => {
            let len = reader.page_text(page).len();
            reader.select_range(page, 0, len)
        }
    }
}

impl ViewJob {
    pub fn priority(&self) -> RenderPriority {
        self.priority
    }

    pub fn is_cancelled(&self) -> bool {
        match &self.kind {
            ViewJobKind::Open { cancel, .. }
            | ViewJobKind::ReadSizes { cancel, .. }
            | ViewJobKind::Search { cancel, .. }
            | ViewJobKind::LoadOutline { cancel, .. }
            | ViewJobKind::LoadLinks { cancel, .. } => cancel.load(Ordering::Acquire),
            ViewJobKind::Select { job, latest, .. } => latest.load(Ordering::Acquire) != *job,
        }
    }

    /// Executes the job against `pool`, calling `emit` for each incremental [`ViewJobResult`]
    /// (e.g. search batches or per-page links). Safe to run on any worker thread.
    pub fn run_streaming(self, pool: &PdfReaderPool, mut emit: impl FnMut(ViewJobResult)) {
        match self.kind {
            ViewJobKind::Open {
                generation,
                source,
                cancel,
            } => {
                if cancel.load(Ordering::Acquire) {
                    return;
                }
                match pool.acquire(&source.file, &source.version, &source.password) {
                    Err(info) => {
                        emit(ViewJobResult {
                            kind: ViewJobResultKind::OpenFailed {
                                generation,
                                info,
                                password: source.password,
                            },
                        });
                    }
                    Ok((mut lease, _)) => {
                        let count = lease.page_count();
                        let first = lease.page_size(1);
                        drop(lease);
                        emit(ViewJobResult {
                            kind: ViewJobResultKind::Opened {
                                generation,
                                count,
                                first,
                                file: source.file,
                                password: source.password,
                            },
                        });
                    }
                }
            }
            ViewJobKind::ReadSizes {
                generation,
                source,
                from,
                laid,
                cancel,
            } => {
                if cancel.load(Ordering::Acquire) || from > laid {
                    return;
                }
                let to = laid.min(from + PdfViewModel::SIZE_CHUNK - 1);
                let mut sizes = Vec::with_capacity((to - from + 1) as usize);
                let Ok((mut lease, _)) =
                    pool.acquire(&source.file, &source.version, &source.password)
                else {
                    return;
                };
                for page in from..=to {
                    if cancel.load(Ordering::Acquire) {
                        break;
                    }
                    sizes.push(lease.page_size(page));
                }
                drop(lease);
                emit(ViewJobResult {
                    kind: ViewJobResultKind::Sizes {
                        generation,
                        from,
                        laid,
                        sizes,
                    },
                });
            }
            ViewJobKind::Search {
                job,
                source,
                query,
                count,
                start,
                cancel,
                ocr,
            } => {
                if cancel.load(Ordering::Acquire) {
                    return;
                }
                let Ok((mut lease, _)) =
                    pool.acquire(&source.file, &source.version, &source.password)
                else {
                    emit(ViewJobResult {
                        kind: ViewJobResultKind::SearchBatch {
                            job,
                            hits: Vec::new(),
                            searched: 0,
                            saw_text: false,
                            done: true,
                            capped: false,
                        },
                    });
                    return;
                };
                let mut batch: Vec<Hit> = Vec::new();
                let mut total = 0usize;
                let mut since_sent = 0i32;
                let mut saw_text = false;
                let mut last_send_ms = pool.now_ms();
                for k in 0..count {
                    if cancel.load(Ordering::Acquire) {
                        return;
                    }
                    let page = (start - 1 + k) % count + 1;
                    let own = lease.page_text(page);
                    if !own.trim().is_empty() {
                        saw_text = true;
                    }
                    let points = lease.page_size(page);
                    let sized = points.width > 0.0 && points.height > 0.0;
                    let room =
                        MAX_PDF_HITS_PER_PAGE.min(PdfViewModel::MAX_HITS.saturating_sub(total));
                    let found = lease.find(page, &query, room);
                    let found_empty = found.is_empty();
                    for h in found {
                        let rects = if sized {
                            h.rects
                                .into_iter()
                                .map(|r| fraction_of(r, points))
                                .collect()
                        } else {
                            Vec::new()
                        };
                        batch.push(Hit {
                            page,
                            start: h.start,
                            rects,
                        });
                        total += 1;
                    }
                    if found_empty
                        && let Some(lookup) = &ocr
                        && letters_in(&own) < PdfViewModel::OCR_MAX_LETTERS
                        && let Some(read) = lookup(&source.file, &source.version, page)
                    {
                        if !read.text.trim().is_empty() {
                            saw_text = true;
                        }
                        for range in find_pdf_text(&read.text, &query, room) {
                            let rects = pdf_range_rects_for_text(&read.text, &read.boxes, range);
                            batch.push(Hit {
                                page,
                                start: range.start,
                                rects,
                            });
                            total += 1;
                        }
                    }
                    let searched = k + 1;
                    since_sent += 1;
                    let capped = total >= PdfViewModel::MAX_HITS;
                    let done = capped || k == count - 1;
                    let now_ms = pool.now_ms();
                    if done || since_sent >= 8 || now_ms.saturating_sub(last_send_ms) >= 100 {
                        emit(ViewJobResult {
                            kind: ViewJobResultKind::SearchBatch {
                                job,
                                hits: std::mem::take(&mut batch),
                                searched,
                                saw_text,
                                done,
                                capped,
                            },
                        });
                        since_sent = 0;
                        last_send_ms = now_ms;
                    }
                    if capped {
                        return;
                    }
                }
            }
            ViewJobKind::Select {
                job,
                source,
                request,
                latest,
            } => {
                if latest.load(Ordering::Acquire) != job {
                    return;
                }
                let page = match &request {
                    SelectRequest::Range { page, .. }
                    | SelectRequest::Word { page, .. }
                    | SelectRequest::All { page } => *page,
                };
                let mut text = String::new();
                let mut rects = Vec::new();
                if let Ok((mut lease, _)) =
                    pool.acquire(&source.file, &source.version, &source.password)
                {
                    let points = lease.page_size(page);
                    if points.width > 0.0 && points.height > 0.0 {
                        let picked = run_select(&mut *lease, points, &request);
                        if !picked.is_empty() {
                            text = picked.text;
                            rects = picked
                                .rects
                                .into_iter()
                                .map(|r| fraction_of(r, points))
                                .collect();
                        }
                    }
                }
                emit(ViewJobResult {
                    kind: ViewJobResultKind::Selection {
                        job,
                        page,
                        text,
                        rects,
                    },
                });
            }
            ViewJobKind::LoadOutline {
                generation,
                source,
                laid,
                cancel,
            } => {
                if cancel.load(Ordering::Acquire) {
                    return;
                }
                let items: Vec<PdfOutlineItem> =
                    match pool.acquire(&source.file, &source.version, &source.password) {
                        Ok((mut lease, _)) => lease.outline(),
                        Err(_) => Vec::new(),
                    };
                if items.is_empty() || cancel.load(Ordering::Acquire) {
                    return;
                }
                let entries = items
                    .into_iter()
                    .map(|item| {
                        let page = if (1..=laid).contains(&item.page) {
                            item.page
                        } else {
                            0
                        };
                        OutlineEntry {
                            title: item.title,
                            level: item.level,
                            page,
                            top: if page > 0 { item.top } else { -1.0 },
                        }
                    })
                    .collect();
                emit(ViewJobResult {
                    kind: ViewJobResultKind::Outline {
                        generation,
                        entries,
                    },
                });
            }
            ViewJobKind::LoadLinks {
                generation,
                source,
                laid,
                wanted,
                cancel,
            } => {
                if cancel.load(Ordering::Acquire) {
                    return;
                }
                let Ok((mut lease, _)) =
                    pool.acquire(&source.file, &source.version, &source.password)
                else {
                    return;
                };
                for page in wanted {
                    if cancel.load(Ordering::Acquire) {
                        return;
                    }
                    let points = lease.page_size(page);
                    if !points.width.is_finite()
                        || !points.height.is_finite()
                        || points.width <= 0.0
                        || points.height <= 0.0
                    {
                        continue;
                    }
                    let found: Vec<PdfLink> = lease.links(page);
                    let mut links = Vec::new();
                    for link in found {
                        if link.url.is_empty() && (link.page < 1 || link.page > laid) {
                            continue;
                        }
                        let r = fraction_of(link.rect, points);
                        links.push(LinkEntry {
                            x: r.x,
                            y: r.y,
                            width: r.w,
                            height: r.h,
                            rect: r,
                            url: link.url,
                            page: link.page,
                            top: link.top,
                        });
                    }
                    if links.is_empty() {
                        continue;
                    }
                    emit(ViewJobResult {
                        kind: ViewJobResultKind::Links {
                            generation,
                            page,
                            links,
                        },
                    });
                }
            }
        }
    }

    /// Executes the job and collects all emitted [`ViewJobResult`]s.
    pub fn run(self, pool: &PdfReaderPool) -> Vec<ViewJobResult> {
        let mut out = Vec::new();
        self.run_streaming(pool, |r| out.push(r));
        out
    }
}

/// PDF viewer state machine (`brulion::pdfview::PdfViewModel`).
pub struct PdfViewModel {
    pool: PdfReaderPool,
    host: Rc<dyn PdfHost>,
    ocr_lookup: Option<OcrLookup>,

    file: String,
    version: String,
    viewport_width: f64,
    viewport_height: f64,
    dpr: f64,
    margin: f64,
    gap: f64,
    max_fit_width: f64,

    status: Status,
    error: String,
    locked: bool,
    total_pages: i32,
    layout: PdfPageLayout,
    fit_width: bool,
    content_x: f64,
    content_y: f64,
    current_page: i32,
    pinned_page: i32,
    pinned_y: f64,
    relayout: bool,
    pages: PdfVisiblePages,
    failed: HashSet<usize>,
    generation: i32,
    open_cancel: Option<Arc<AtomicBool>>,
    reload_queued: bool,

    keep_page: i32,
    keep_fraction: f64,
    keep_scale: f64,
    keep_fit: bool,

    settle_timer_active: bool,
    detail_revision: i32,
    settled_scale: f64,
    settled_rect: Rect,

    search_available: bool,
    search_text: String,
    searched_text: String,
    search_timer_active: bool,
    hits: Vec<Hit>,
    current_hit: Option<usize>,
    current_hit_page: i32,
    current_hit_start: usize,
    searching: bool,
    searched_pages: i32,
    hits_capped: bool,
    textless: bool,
    hit_revision: i32,
    search_job: i32,
    search_cancel: Option<Arc<AtomicBool>>,

    password_available: bool,
    password_rejected: bool,
    password: String,
    held_password_file: String,

    selection_available: bool,
    selected_text: String,
    selection_page: i32,
    selection_rects: Vec<Rect>,
    selection_revision: i32,
    select_job: i32,
    latest_select_job: Arc<AtomicI32>,

    outline: Vec<OutlineEntry>,
    links: HashMap<i32, Vec<LinkEntry>>,
    links_asked: HashSet<i32>,
    link_revision: i32,

    jobs: Vec<ViewJob>,
    events: Vec<ViewModelEvent>,
}

impl fmt::Debug for PdfViewModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PdfViewModel")
            .field("file", &self.file)
            .field("version", &self.version)
            .field("status", &self.status)
            .field("page_count", &self.page_count())
            .field("current_page", &self.current_page)
            .field("locked", &self.locked)
            .field("unlocked", &self.unlocked())
            .finish()
    }
}

impl Drop for PdfViewModel {
    fn drop(&mut self) {
        if let Some(flag) = &self.open_cancel {
            flag.store(true, Ordering::Release);
        }
        if let Some(flag) = &self.search_cancel {
            flag.store(true, Ordering::Release);
        }
        self.latest_select_job.store(-1, Ordering::Release);
        self.release_password();
    }
}

impl PdfViewModel {
    pub const OCR_MAX_LETTERS: usize = 8;
    pub const MAX_VIEWER_PAGES: i32 = 20_000;
    pub const MAX_HITS: usize = 5000;
    pub const SIZE_CHUNK: i32 = 64;
    pub const SEARCH_DEBOUNCE_MS: i32 = 250;
    pub const SETTLE_MS: i32 = 150;
    pub const MAX_LINK_PAGES: usize = 64;

    pub fn new(pool: PdfReaderPool, host: Rc<dyn PdfHost>) -> Self {
        let caps = pool.capabilities();
        let mut layout = PdfPageLayout::new();
        layout.set_geometry(0.0, 16.0, 12.0, 1e6);
        Self {
            pool,
            host,
            ocr_lookup: None,
            file: String::new(),
            version: String::new(),
            viewport_width: 0.0,
            viewport_height: 0.0,
            dpr: 1.0,
            margin: 16.0,
            gap: 12.0,
            max_fit_width: 1e6,
            status: Status::Loading,
            error: String::new(),
            locked: false,
            total_pages: 0,
            layout,
            fit_width: true,
            content_x: 0.0,
            content_y: 0.0,
            current_page: 0,
            pinned_page: 0,
            pinned_y: 0.0,
            relayout: false,
            pages: PdfVisiblePages::default(),
            failed: HashSet::new(),
            generation: 0,
            open_cancel: None,
            reload_queued: false,
            keep_page: 0,
            keep_fraction: 0.0,
            keep_scale: 0.0,
            keep_fit: true,
            settle_timer_active: false,
            detail_revision: 0,
            settled_scale: 0.0,
            settled_rect: Rect::default(),
            search_available: caps.text,
            search_text: String::new(),
            searched_text: String::new(),
            search_timer_active: false,
            hits: Vec::new(),
            current_hit: None,
            current_hit_page: 0,
            current_hit_start: 0,
            searching: false,
            searched_pages: 0,
            hits_capped: false,
            textless: false,
            hit_revision: 0,
            search_job: 0,
            search_cancel: None,
            password_available: caps.password,
            password_rejected: false,
            password: String::new(),
            held_password_file: String::new(),
            selection_available: caps.selection,
            selected_text: String::new(),
            selection_page: 0,
            selection_rects: Vec::new(),
            selection_revision: 0,
            select_job: 0,
            latest_select_job: Arc::new(AtomicI32::new(0)),
            outline: Vec::new(),
            links: HashMap::new(),
            links_asked: HashSet::new(),
            link_revision: 0,
            jobs: Vec::new(),
            events: Vec::new(),
        }
    }

    /// Sets the OCR text lookup used when searching scanned pages with fewer than
    /// [`Self::OCR_MAX_LETTERS`] letters in their own PDF text layer.
    pub fn set_ocr_lookup(&mut self, lookup: Option<OcrLookup>) {
        self.ocr_lookup = lookup;
    }

    // ---- Inputs -------------------------------------------------------------------------------

    pub fn file(&self) -> &str {
        &self.file
    }

    pub fn set_file(&mut self, file: impl Into<String>) {
        let file = file.into();
        if file == self.file {
            return;
        }
        self.file = file;
        self.password.clear();
        self.password_rejected = false;
        self.release_password();
        self.keep_page = 0;
        self.keep_scale = 0.0;
        self.keep_fit = true;
        self.events.push(ViewModelEvent::SourceChanged);
        self.schedule_reload();
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn set_version(&mut self, version: impl Into<String>) {
        let version = version.into();
        if version == self.version {
            return;
        }
        self.version = version;
        self.events.push(ViewModelEvent::SourceChanged);
        self.keep_position();
        self.schedule_reload();
    }

    pub fn viewport_width(&self) -> f64 {
        self.viewport_width
    }

    pub fn set_viewport_width(&mut self, width: f64) {
        if fuzzy_compare(width + 1.0, self.viewport_width + 1.0) {
            return;
        }
        self.viewport_width = qmax(0.0, width);
        self.events.push(ViewModelEvent::GeometryInputChanged);
        self.apply_geometry();
    }

    pub fn viewport_height(&self) -> f64 {
        self.viewport_height
    }

    pub fn set_viewport_height(&mut self, height: f64) {
        if fuzzy_compare(height + 1.0, self.viewport_height + 1.0) {
            return;
        }
        self.viewport_height = qmax(0.0, height);
        self.events.push(ViewModelEvent::GeometryInputChanged);
        self.update_visible();
        self.update_current_page();
        self.pages.geometry_changed();
    }

    pub fn device_pixel_ratio(&self) -> f64 {
        self.dpr
    }

    pub fn set_device_pixel_ratio(&mut self, ratio: f64) {
        if !ratio.is_finite() || ratio <= 0.0 || fuzzy_compare(ratio, self.dpr) {
            return;
        }
        self.dpr = ratio;
        self.events.push(ViewModelEvent::GeometryInputChanged);
        self.pages.geometry_changed();
    }

    pub fn margin(&self) -> f64 {
        self.margin
    }

    pub fn set_margin(&mut self, margin: f64) {
        if fuzzy_compare(margin + 1.0, self.margin + 1.0) {
            return;
        }
        self.margin = margin;
        self.events.push(ViewModelEvent::GeometryInputChanged);
        self.apply_geometry();
    }

    pub fn gap(&self) -> f64 {
        self.gap
    }

    pub fn set_gap(&mut self, gap: f64) {
        if fuzzy_compare(gap + 1.0, self.gap + 1.0) {
            return;
        }
        self.gap = gap;
        self.events.push(ViewModelEvent::GeometryInputChanged);
        self.apply_geometry();
    }

    pub fn max_fit_width(&self) -> f64 {
        self.max_fit_width
    }

    pub fn set_max_fit_width(&mut self, width: f64) {
        if fuzzy_compare(width + 1.0, self.max_fit_width + 1.0) {
            return;
        }
        self.max_fit_width = width;
        self.events.push(ViewModelEvent::GeometryInputChanged);
        self.apply_geometry();
    }

    pub fn two_pages(&self) -> bool {
        self.layout.two_pages()
    }

    pub fn set_two_pages(&mut self, on: bool) {
        self.apply_spread(on, self.layout.cover_alone());
    }

    pub fn cover_alone(&self) -> bool {
        self.layout.cover_alone()
    }

    pub fn set_cover_alone(&mut self, on: bool) {
        self.apply_spread(self.layout.two_pages(), on);
    }

    // ---- Outputs ------------------------------------------------------------------------------

    pub fn status(&self) -> Status {
        self.status
    }

    pub fn error(&self) -> &str {
        &self.error
    }

    pub fn locked(&self) -> bool {
        self.locked
    }

    pub fn password_available(&self) -> bool {
        self.password_available
    }

    pub fn set_password_available(&mut self, available: bool) {
        if available == self.password_available {
            return;
        }
        self.password_available = available;
        self.events.push(ViewModelEvent::StatusChanged);
    }

    pub fn password_rejected(&self) -> bool {
        self.password_rejected
    }

    pub fn unlocked(&self) -> bool {
        self.status == Status::Ready && !self.password.is_empty()
    }

    pub fn page_count(&self) -> i32 {
        self.layout.count() as i32
    }

    pub fn total_pages(&self) -> i32 {
        self.total_pages
    }

    pub fn scale(&self) -> f64 {
        self.layout.scale()
    }

    pub fn zoom_percent(&self) -> i32 {
        (self.layout.scale() / PdfPageLayout::POINTS_TO_LOGICAL * 100.0).round() as i32
    }

    pub fn fit_width(&self) -> bool {
        self.fit_width
    }

    pub fn content_width(&self) -> f64 {
        self.layout.content_size().width
    }

    pub fn content_height(&self) -> f64 {
        self.layout.content_size().height
    }

    pub fn min_scale(&self) -> f64 {
        PdfPageLayout::MIN_SCALE
    }

    pub fn max_scale(&self) -> f64 {
        PdfPageLayout::MAX_SCALE
    }

    pub fn current_page(&self) -> i32 {
        self.current_page
    }

    pub fn detail_revision(&self) -> i32 {
        self.detail_revision
    }

    pub fn visible_pages(&self) -> &PdfVisiblePages {
        &self.pages
    }

    /// Reads all roles for `row` of [`Self::visible_pages`].
    pub fn visible_page_row(&self, row: usize) -> Option<VisiblePageRow> {
        let index = self.pages.page_index_at_row(row)?;
        let rect = self.rect_of_index(index);
        let base = self.base_size_of_index(index);
        let page = index as i32 + 1;
        let detail = self.detail(page);
        Some(VisiblePageRow {
            page,
            x: rect.x,
            y: rect.y,
            width: rect.w,
            height: rect.h,
            base_width: base.width.ceil(),
            base_height: base.height.ceil(),
            failed: self.failed_index(index),
            detail_url: detail.as_ref().map_or_else(String::new, |d| d.url.clone()),
            detail_box: detail.map_or_else(Rect::default, |d| d.rect),
        })
    }

    pub fn search_available(&self) -> bool {
        self.search_available
    }

    pub fn set_search_available(&mut self, available: bool) {
        if available == self.search_available {
            return;
        }
        self.search_available = available;
        self.events.push(ViewModelEvent::SearchAvailableChanged);
        if !available {
            self.clear_search();
        }
    }

    pub fn search_text(&self) -> &str {
        &self.search_text
    }

    pub fn searched_text(&self) -> &str {
        &self.searched_text
    }

    pub fn hit_count(&self) -> usize {
        self.hits.len()
    }

    /// 0-based index of the current search hit, or `None` when there are no hits.
    pub fn current_hit(&self) -> Option<usize> {
        self.current_hit
    }

    pub fn searching(&self) -> bool {
        self.searching
    }

    pub fn searched_pages(&self) -> i32 {
        self.searched_pages
    }

    pub fn hits_capped(&self) -> bool {
        self.hits_capped
    }

    pub fn textless(&self) -> bool {
        self.textless
    }

    pub fn hit_revision(&self) -> i32 {
        self.hit_revision
    }

    pub fn selection_available(&self) -> bool {
        self.selection_available
    }

    pub fn set_selection_available(&mut self, available: bool) {
        if available == self.selection_available {
            return;
        }
        self.selection_available = available;
        self.events.push(ViewModelEvent::SelectionAvailableChanged);
        if !available {
            self.clear_selection();
        }
    }

    pub fn selected_text(&self) -> &str {
        &self.selected_text
    }

    pub fn selection_page(&self) -> i32 {
        self.selection_page
    }

    pub fn selection_revision(&self) -> i32 {
        self.selection_revision
    }

    pub fn selection_anchor(&self) -> Rect {
        self.selection_rects.first().copied().unwrap_or_default()
    }

    pub fn selection_page_rect(&self) -> Rect {
        if self.selection_page > 0 {
            self.page_rect(self.selection_page)
        } else {
            Rect::default()
        }
    }

    pub fn outline(&self) -> &[OutlineEntry] {
        &self.outline
    }

    /// Index of the last outline entry leading to `page` or an earlier page, or `None`.
    pub fn outline_index_for_page(&self, page: i32) -> Option<usize> {
        let mut best = None;
        for (i, entry) in self.outline.iter().enumerate() {
            if (1..=page).contains(&entry.page) {
                best = Some(i);
            }
        }
        best
    }

    pub fn link_revision(&self) -> i32 {
        self.link_revision
    }

    // ---- Host timers, queues, jobs, and events ------------------------------------------------

    pub fn reload_queued(&self) -> bool {
        self.reload_queued
    }

    /// Executes the coalesced `open()` scheduled by `set_file` / `set_version`.
    pub fn run_queued(&mut self) {
        if !self.reload_queued {
            return;
        }
        self.reload_queued = false;
        self.open();
    }

    pub fn settle_timer_active(&self) -> bool {
        self.settle_timer_active
    }

    pub fn fire_settle_timer(&mut self) {
        if self.settle_timer_active {
            self.settle();
        }
    }

    pub fn search_timer_active(&self) -> bool {
        self.search_timer_active
    }

    pub fn fire_search_timer(&mut self) {
        if self.search_timer_active {
            self.start_search();
        }
    }

    pub fn take_events(&mut self) -> Vec<ViewModelEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn take_visible_page_events(&mut self) -> Vec<VisiblePagesEvent> {
        self.pages.take_events()
    }

    pub fn take_jobs(&mut self) -> Vec<ViewJob> {
        std::mem::take(&mut self.jobs)
    }

    /// Executes the single highest-priority queued job (after running any queued reload) and
    /// applies its results. Returns `false` when no job was queued.
    pub fn step_next_job(&mut self) -> bool {
        if self.reload_queued {
            self.run_queued();
        }
        if self.jobs.is_empty() {
            return false;
        }
        let best_idx = self
            .jobs
            .iter()
            .enumerate()
            .max_by_key(|&(_, j)| j.priority())
            .map_or(0, |(i, _)| i);
        let job = self.jobs.remove(best_idx);
        let results = job.run(&self.pool);
        for res in results {
            self.apply_job_result(res);
        }
        true
    }

    /// Convenience helper for single-threaded hosts and tests: runs any queued reload and drains
    /// all queued jobs (including follow-up jobs like size chunks, outline, and links) in
    /// descending priority order until idle.
    pub fn drain_jobs(&mut self) {
        while self.reload_queued || !self.jobs.is_empty() {
            if !self.step_next_job() {
                break;
            }
        }
    }

    /// Applies one [`ViewJobResult`] delivered from a worker thread.
    pub fn apply_job_result(&mut self, result: ViewJobResult) {
        match result.kind {
            ViewJobResultKind::Opened {
                generation,
                count,
                first,
                file,
                password,
            } => {
                if generation == self.generation {
                    self.opened(count, first, &file, &password);
                }
            }
            ViewJobResultKind::OpenFailed {
                generation,
                info,
                password,
            } => {
                if generation == self.generation {
                    self.open_failed(&info, &password);
                }
            }
            ViewJobResultKind::Sizes {
                generation,
                from,
                laid,
                sizes,
            } => {
                if generation != self.generation {
                    return;
                }
                let to = laid.min(from + Self::SIZE_CHUNK - 1);
                self.sizes_arrived(generation, from, &sizes);
                if to < laid
                    && let Some(cancel) = &self.open_cancel
                    && !cancel.load(Ordering::Acquire)
                {
                    self.jobs.push(ViewJob {
                        priority: RenderPriority::Sizes,
                        kind: ViewJobKind::ReadSizes {
                            generation,
                            source: self.current_source(),
                            from: to + 1,
                            laid,
                            cancel: Arc::clone(cancel),
                        },
                    });
                }
            }
            ViewJobResultKind::SearchBatch {
                job,
                hits,
                searched,
                saw_text,
                done,
                capped,
            } => {
                self.search_batch(job, hits, searched, saw_text, done, capped);
            }
            ViewJobResultKind::Selection {
                job,
                page,
                text,
                rects,
            } => {
                self.selection_arrived(job, page, text, rects);
            }
            ViewJobResultKind::Outline {
                generation,
                entries,
            } => {
                if generation != self.generation {
                    return;
                }
                self.outline = entries;
                self.events.push(ViewModelEvent::OutlineChanged);
            }
            ViewJobResultKind::Links {
                generation,
                page,
                links,
            } => {
                self.links_arrived(generation, page, links);
            }
        }
    }

    /// Forwards a `ReaderPoolEvent::PageFailed` notification into this model.
    pub fn on_page_failed(&mut self, file: &str, version: &str, page: i32) {
        if file != self.file || version != self.version || page < 1 {
            return;
        }
        let index = (page - 1) as usize;
        self.failed.insert(index);
        self.pages.page_changed(index);
    }

    // ---- Navigation, zoom, layout, pictures ---------------------------------------------------

    pub fn set_viewport(&mut self, content_x: f64, content_y: f64) {
        if !content_x.is_finite() || !content_y.is_finite() {
            return;
        }
        self.content_x = content_x;
        self.content_y = content_y;
        if self.pinned_page > 0 && !self.relayout && (content_y - self.pinned_y).abs() > 1.0 {
            self.pinned_page = 0;
        }
        self.update_visible();
        self.update_current_page();
        self.settle_timer_active = true;
    }

    pub fn settle(&mut self) {
        self.settle_timer_active = false;
        self.settled_scale = self.layout.scale();
        self.settled_rect = Rect::new(
            self.content_x,
            self.content_y,
            self.viewport_width,
            self.viewport_height,
        );
        self.detail_revision += 1;
        self.events.push(ViewModelEvent::DetailChanged);
        self.pages.details_changed();
    }

    /// Rectangle of 1-based `page` in content coordinates.
    pub fn page_rect(&self, page: i32) -> Rect {
        if page < 1 {
            return Rect::default();
        }
        self.layout.rect((page - 1) as usize)
    }

    /// 1-based page at content `(x, y)` (`0` when not ready, non-finite, or empty).
    pub fn page_at(&self, x: f64, y: f64) -> i32 {
        if self.status != Status::Ready || !x.is_finite() || !y.is_finite() {
            return 0;
        }
        self.layout
            .index_at_point(Point::new(x, y))
            .map_or(0, |i| i as i32 + 1)
    }

    /// Content scroll position showing 1-based `page` from `fraction` of its height.
    pub fn position_for_page(&self, page: i32, fraction: f64) -> Point {
        let count = self.layout.count();
        if count == 0 {
            return Point::default();
        }
        let index = (page.clamp(1, count as i32) - 1) as usize;
        let r = self.layout.rect(index);
        if r.is_null() {
            return Point::default();
        }
        let top = if fraction > 0.0 {
            r.y + fraction * r.height()
        } else {
            r.y - qmin(self.gap / 2.0, r.y)
        };
        let x = if r.right() <= self.content_x || r.left() >= self.content_x + self.viewport_width {
            r.x - self.margin
        } else {
            self.content_x
        };
        self.clamped_position(Point::new(x, top))
    }

    /// Content scroll position showing 1-based `page` from normalized vertical offset `top`
    /// (`< 0.0` or non-finite means page top), offset slightly above by `gap`.
    pub fn position_for_target(&self, page: i32, top: f64) -> Point {
        let at = self.position_for_page(page, 0.0);
        if !top.is_finite() || top < 0.0 {
            return at;
        }
        let count = self.layout.count();
        if count == 0 {
            return Point::default();
        }
        let index = (page.clamp(1, count as i32) - 1) as usize;
        let r = self.layout.rect(index);
        if r.is_null() {
            return Point::default();
        }
        self.clamped_position(Point::new(
            at.x,
            r.y + qmin(top, 1.0) * r.height() - self.gap,
        ))
    }

    pub fn pin_page(&mut self, page: i32) {
        self.pinned_page = if self.layout.count() > 0 {
            page.clamp(1, self.layout.count() as i32)
        } else {
            0
        };
        self.pinned_y = self.content_y;
        self.update_current_page();
    }

    pub fn zoom_around(&mut self, factor: f64, viewport_point: Point) -> Point {
        if !factor.is_finite() || factor <= 0.0 {
            return Point::new(self.content_x, self.content_y);
        }
        self.apply_scale(self.layout.scale() * factor, viewport_point, false)
    }

    pub fn set_scale_around(&mut self, scale: f64, viewport_point: Point) -> Point {
        if !scale.is_finite() || scale <= 0.0 {
            return Point::new(self.content_x, self.content_y);
        }
        self.apply_scale(scale, viewport_point, false)
    }

    pub fn fit_to_width(&mut self, viewport_point: Point) -> Point {
        let fit = self.layout.fit_width_scale();
        self.apply_scale(fit, viewport_point, true)
    }

    /// Base picture URL `image://pdfview/<encoded_file>?page=N&v=<encoded_version>&w=…&h=…` for
    /// 1-based `page` (empty string when out of range or no file is set).
    pub fn page_url(&self, page: i32) -> String {
        if page < 1 || self.file.is_empty() {
            return String::new();
        }
        let r = self.layout.rect((page - 1) as usize);
        if r.is_empty() {
            return String::new();
        }
        format!(
            "image://pdfview/{}?page={}&v={}&w={}&h={}",
            percent_encoded(&self.file),
            page,
            percent_encoded(&self.version),
            number_f(r.width(), 2),
            number_f(r.height(), 2),
        )
    }

    /// High-resolution visible detail tile for 1-based `page`, or `None` when the base picture
    /// already covers the full resolution or the viewport has not settled at the current scale.
    pub fn detail(&self, page: i32) -> Option<DetailTile> {
        if page < 1 || self.status != Status::Ready {
            return None;
        }
        let index = (page - 1) as usize;
        let r = self.layout.rect(index);
        if r.is_empty() || (self.settled_scale - self.layout.scale()).abs() > 1e-9 {
            return None;
        }
        if self.base_size_of_index(index).width >= 0.98 * r.width() {
            return None;
        }
        let visible = rect_intersected(self.settled_rect, r);
        if visible.is_empty() {
            return None;
        }
        const SNAP: f64 = 64.0;
        let x0 = qmax(0.0, ((visible.left() - r.x - SNAP) / SNAP).floor() * SNAP);
        let y0 = qmax(0.0, ((visible.top() - r.y - SNAP) / SNAP).floor() * SNAP);
        let x1 = qmin(
            r.width(),
            ((visible.right() - r.x + SNAP) / SNAP).ceil() * SNAP,
        );
        let y1 = qmin(
            r.height(),
            ((visible.bottom() - r.y + SNAP) / SNAP).ceil() * SNAP,
        );
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let base_url = self.page_url(page);
        if base_url.is_empty() {
            return None;
        }
        let w = x1 - x0;
        let h = y1 - y0;
        let url = format!(
            "{base_url}&clip={},{},{},{}",
            number_f(x0, 2),
            number_f(y0, 2),
            number_f(w, 2),
            number_f(h, 2),
        );
        Some(DetailTile {
            url,
            x: x0,
            y: y0,
            width: w,
            height: h,
            rect: Rect::new(x0, y0, w, h),
        })
    }

    pub fn rect_of_index(&self, index: usize) -> Rect {
        self.layout.rect(index)
    }

    pub fn base_size_of_index(&self, index: usize) -> Size {
        let r = self.layout.rect(index);
        if r.is_empty() {
            return Size::default();
        }
        let viewport = self.viewport_width * self.viewport_height;
        let page = r.width() * r.height();
        let k = if viewport > 0.0 {
            qmin(1.0, (viewport / page).sqrt())
        } else {
            1.0
        };
        Size::new(qmax(1.0, r.width() * k), qmax(1.0, r.height() * k))
    }

    pub fn failed_index(&self, index: usize) -> bool {
        self.failed.contains(&index)
    }

    // ---- Search -------------------------------------------------------------------------------

    pub fn set_search_text(&mut self, text: impl Into<String>) {
        let text = text.into();
        if text == self.search_text {
            return;
        }
        self.search_text = text;
        if !self.search_available {
            self.events.push(ViewModelEvent::SearchChanged);
            return;
        }
        self.cancel_search();
        if self.search_text.trim().is_empty() {
            self.start_search();
            return;
        }
        self.searching = true;
        self.events.push(ViewModelEvent::SearchChanged);
        self.search_timer_active = true;
    }

    pub fn clear_search(&mut self) {
        self.search_timer_active = false;
        let changed = !self.search_text.is_empty();
        self.search_text.clear();
        self.start_search();
        if changed {
            self.events.push(ViewModelEvent::SearchChanged);
        }
    }

    pub fn hit_rects(&self, page: i32) -> Vec<HitRect> {
        let mut out = Vec::new();
        let start_idx = self.hits.partition_point(|h| h.page < page);
        for (offset, hit) in self.hits[start_idx..].iter().enumerate() {
            if hit.page != page {
                break;
            }
            let current = self.current_hit == Some(start_idx + offset);
            for &r in &hit.rects {
                out.push(HitRect {
                    x: r.x,
                    y: r.y,
                    width: r.w,
                    height: r.h,
                    rect: r,
                    current,
                });
            }
        }
        out
    }

    /// Advances to the next search hit and returns the viewport scroll target, or `None` when
    /// there are no hits.
    pub fn next_hit(&mut self) -> Option<Point> {
        if self.hits.is_empty() {
            return None;
        }
        let next = match self.current_hit {
            Some(idx) => (idx + 1) % self.hits.len(),
            None => 0,
        };
        self.current_hit = Some(next);
        self.current_hit_page = self.hits[next].page;
        self.current_hit_start = self.hits[next].start;
        self.hit_revision += 1;
        self.events.push(ViewModelEvent::SearchChanged);
        self.position_for_hit(next)
    }

    /// Moves to the previous search hit and returns the viewport scroll target, or `None` when
    /// there are no hits.
    pub fn previous_hit(&mut self) -> Option<Point> {
        if self.hits.is_empty() {
            return None;
        }
        let prev = match self.current_hit {
            Some(idx) if idx > 0 => idx - 1,
            _ => self.hits.len() - 1,
        };
        self.current_hit = Some(prev);
        self.current_hit_page = self.hits[prev].page;
        self.current_hit_start = self.hits[prev].start;
        self.hit_revision += 1;
        self.events.push(ViewModelEvent::SearchChanged);
        self.position_for_hit(prev)
    }

    // ---- Reload & Password --------------------------------------------------------------------

    pub fn reload(&mut self) {
        self.keep_position();
        self.open();
    }

    pub fn unlock(&mut self, password: impl Into<String>) {
        self.password = password.into();
        self.password_rejected = false;
        self.open();
    }

    // ---- Selection & Links --------------------------------------------------------------------

    pub fn select_text(&mut self, page: i32, from: Point, to: Point) {
        if !from.x.is_finite() || !from.y.is_finite() || !to.x.is_finite() || !to.y.is_finite() {
            return;
        }
        self.start_selection(page, SelectRequest::Range { page, from, to });
    }

    pub fn select_word(&mut self, page: i32, at: Point) {
        if !at.x.is_finite() || !at.y.is_finite() {
            return;
        }
        self.start_selection(page, SelectRequest::Word { page, at });
    }

    pub fn select_all(&mut self, page: i32) {
        self.start_selection(page, SelectRequest::All { page });
    }

    pub fn clear_selection(&mut self) {
        self.select_job += 1;
        self.latest_select_job
            .store(self.select_job, Ordering::Release);
        if self.selection_page == 0 && self.selected_text.is_empty() {
            return;
        }
        self.selected_text.clear();
        self.selection_page = 0;
        self.selection_rects.clear();
        self.selection_revision += 1;
        self.emit_selection_changed();
    }

    pub fn selection_rects(&self, page: i32) -> Vec<SelectionRect> {
        if page < 1 || page != self.selection_page {
            return Vec::new();
        }
        self.selection_rects
            .iter()
            .map(|&r| SelectionRect {
                x: r.x,
                y: r.y,
                width: r.w,
                height: r.h,
                rect: r,
            })
            .collect()
    }

    pub fn copy_selection(&self) -> bool {
        if self.selected_text.is_empty() {
            return false;
        }
        self.host.copy_to_clipboard(&self.selected_text)
    }

    pub fn link_rects(&self, page: i32) -> &[LinkEntry] {
        self.links.get(&page).map_or(&[], Vec::as_slice)
    }

    // ---- Internal helpers ---------------------------------------------------------------------

    fn current_source(&self) -> Source {
        Source {
            file: self.file.clone(),
            version: self.version.clone(),
            password: self.password.clone(),
        }
    }

    fn emit_layout_changed(&mut self) {
        self.events.push(ViewModelEvent::LayoutChanged);
        self.events.push(ViewModelEvent::SelectionPageRectChanged);
    }

    fn emit_selection_changed(&mut self) {
        self.events.push(ViewModelEvent::SelectionChanged);
        self.events.push(ViewModelEvent::SelectionPageRectChanged);
    }

    fn schedule_reload(&mut self) {
        self.generation += 1;
        self.reload_queued = true;
    }

    fn keep_position(&mut self) {
        if self.status != Status::Ready || self.current_page <= 0 {
            return;
        }
        let r = self.layout.rect((self.current_page - 1) as usize);
        self.keep_page = self.current_page;
        self.keep_fraction = if r.height() > 0.0 {
            ((self.content_y - r.y) / r.height()).clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.keep_scale = self.layout.scale();
        self.keep_fit = self.fit_width;
    }

    fn release_password(&mut self) {
        if self.held_password_file.is_empty() {
            return;
        }
        let file = std::mem::take(&mut self.held_password_file);
        self.pool.release_password(&file);
    }

    fn set_status(&mut self, status: Status) {
        self.status = status;
        self.events.push(ViewModelEvent::StatusChanged);
    }

    fn fail(&mut self, message: String, locked: bool) {
        self.error = message;
        self.locked = locked;
        self.layout.set_pages(&[]);
        self.total_pages = 0;
        self.pages.reset();
        self.set_status(Status::Failed);
        self.emit_layout_changed();
        self.update_current_page();
    }

    fn open(&mut self) {
        self.generation += 1;
        self.pinned_page = 0;
        if let Some(flag) = &self.open_cancel {
            flag.store(true, Ordering::Release);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.open_cancel = Some(Arc::clone(&cancel));
        self.cancel_search();
        self.pages.reset();
        self.failed.clear();
        self.error.clear();
        self.locked = false;
        self.clear_selection();
        self.links.clear();
        self.links_asked.clear();
        self.link_revision += 1;
        self.events.push(ViewModelEvent::LinksChanged);
        if !self.outline.is_empty() {
            self.outline.clear();
            self.events.push(ViewModelEvent::OutlineChanged);
        }
        if self.file.is_empty() || !self.pool.capabilities().available {
            self.layout.set_pages(&[]);
            let next = if self.file.is_empty() {
                Status::Loading
            } else {
                Status::Unsupported
            };
            self.set_status(next);
            self.emit_layout_changed();
            return;
        }
        if !self.host.file_exists(&self.file) {
            let msg = tr!(
                "brulion::pdfview::PdfViewModel",
                "The file is no longer in the notebook."
            );
            self.fail(msg, false);
            return;
        }
        self.set_status(Status::Loading);
        let generation = self.generation;
        let source = self.current_source();
        self.jobs.push(ViewJob {
            priority: RenderPriority::Sizes,
            kind: ViewJobKind::Open {
                generation,
                source,
                cancel,
            },
        });
    }

    fn open_failed(&mut self, info: &PdfInfo, password: &str) {
        let locked = info.locked;
        let empty = info.pages == 0 || info.error.contains("no pages");
        self.password_rejected = locked && !password.is_empty();
        if locked {
            self.password.clear();
            self.release_password();
        }
        let msg = if locked && self.password_available {
            tr!(
                "brulion::pdfview::PdfViewModel",
                "This PDF is protected with a password."
            )
        } else if locked {
            tr!(
                "brulion::pdfview::PdfViewModel",
                "This PDF is protected with a password: Brulion cannot open it."
            )
        } else if empty {
            tr!("brulion::pdfview::PdfViewModel", "This PDF has no pages.")
        } else {
            tr!("brulion::pdfview::PdfViewModel", "This PDF cannot be read.")
        };
        self.fail(msg, locked);
    }

    fn opened(&mut self, count: i32, first: Size, file: &str, password: &str) {
        if count <= 0 {
            let msg = tr!("brulion::pdfview::PdfViewModel", "This PDF has no pages.");
            self.fail(msg, false);
            return;
        }
        self.password_rejected = false;
        if !password.is_empty() && self.held_password_file != file {
            self.release_password();
            self.pool.hold_password(file, password);
            self.held_password_file = file.to_owned();
        }
        self.total_pages = count;
        let laid = count.min(Self::MAX_VIEWER_PAGES);
        let initial_pages = vec![first; laid as usize];
        self.layout.set_pages(&initial_pages);
        self.fit_width = self.keep_fit || !(self.keep_scale.is_finite() && self.keep_scale > 0.0);
        if !self.fit_width {
            self.layout.set_scale(self.keep_scale);
        }
        self.set_status(Status::Ready);
        let events_before_geometry = self.events.len();
        self.apply_geometry();
        // `opened` immediately computes the final viewport position, pins `keep_page`, and emits
        // `MoveViewport` below. Drop any intermediate `MoveViewport` queued by `apply_geometry` so
        // asynchronous event consumers do not replay it after `pin_page` and clear the pin.
        let geometry_events = self.events.split_off(events_before_geometry);
        self.events.extend(
            geometry_events
                .into_iter()
                .filter(|event| !matches!(event, ViewModelEvent::MoveViewport { .. })),
        );
        let at = if self.keep_page > 0 {
            self.position_for_page(self.keep_page, self.keep_fraction)
        } else {
            Point::default()
        };
        self.content_x = at.x;
        self.content_y = at.y;
        if self.keep_page > 0 {
            self.pin_page(self.keep_page);
        }
        self.update_visible();
        self.update_current_page();
        self.events
            .push(ViewModelEvent::MoveViewport { x: at.x, y: at.y });
        if !self.search_text.trim().is_empty() {
            self.start_search();
        }
        self.load_outline();
        if laid >= 2
            && let Some(cancel) = &self.open_cancel
        {
            self.jobs.push(ViewJob {
                priority: RenderPriority::Sizes,
                kind: ViewJobKind::ReadSizes {
                    generation: self.generation,
                    source: self.current_source(),
                    from: 2,
                    laid,
                    cancel: Arc::clone(cancel),
                },
            });
        }
    }

    fn sizes_arrived(&mut self, generation: i32, from: i32, sizes: &[Size]) {
        if generation != self.generation || self.status != Status::Ready || from < 1 {
            return;
        }
        let anchor = self.layout.anchor_at(Point::new(
            self.content_x + self.viewport_width / 2.0,
            self.content_y,
        ));
        let before = self.layout.scale();
        if !self.layout.set_page_sizes((from - 1) as usize, sizes) {
            return;
        }
        if self.fit_width {
            let fit = self.layout.fit_width_scale();
            self.layout.set_scale(fit);
        }
        self.relayout = true;
        let point = self.layout.point_of(anchor);
        let mut at =
            self.clamped_position(Point::new(point.x - self.viewport_width / 2.0, point.y));
        if self.pinned_page > 0 {
            at = self.position_for_page(self.pinned_page, 0.0);
            self.pinned_y = at.y;
        }
        self.emit_layout_changed();
        self.pages.geometry_changed();
        if (at.x - self.content_x).abs() > 0.5 || (at.y - self.content_y).abs() > 0.5 {
            self.content_x = at.x;
            self.content_y = at.y;
            self.events
                .push(ViewModelEvent::MoveViewport { x: at.x, y: at.y });
        }
        self.relayout = false;
        self.update_visible();
        self.update_current_page();
        if (before - self.layout.scale()).abs() > f64::EPSILON {
            self.settle_timer_active = true;
        }
    }

    fn apply_geometry(&mut self) {
        let anchor = self
            .layout
            .anchor_at(Point::new(self.content_x, self.content_y));
        self.relayout = true;
        self.layout.set_geometry(
            self.viewport_width,
            self.margin,
            self.gap,
            self.max_fit_width,
        );
        if self.fit_width {
            let fit = self.layout.fit_width_scale();
            self.layout.set_scale(fit);
        }
        self.emit_layout_changed();
        self.pages.geometry_changed();
        if self.status == Status::Ready
            && let Some(anchor_idx) = anchor.index
            && self.fit_width
        {
            let point = if self.pinned_page > 0 {
                self.position_for_page(self.pinned_page, 0.0)
            } else {
                self.layout.point_of(Anchor {
                    index: Some(anchor_idx),
                    fx: 0.0,
                    fy: anchor.fy,
                })
            };
            let at = self.clamped_position(Point::new(0.0, point.y));
            if self.pinned_page > 0 {
                self.pinned_y = at.y;
            }
            if (at.y - self.content_y).abs() > 0.5 || (at.x - self.content_x).abs() > 0.5 {
                self.content_x = at.x;
                self.content_y = at.y;
                self.events
                    .push(ViewModelEvent::MoveViewport { x: at.x, y: at.y });
            }
        }
        self.relayout = false;
        self.update_visible();
        self.update_current_page();
    }

    fn clamped_position(&self, content: Point) -> Point {
        let size = self.layout.content_size();
        let max_x = qmax(0.0, size.width - self.viewport_width);
        let max_y = qmax(0.0, size.height - self.viewport_height);
        Point::new(content.x.clamp(0.0, max_x), content.y.clamp(0.0, max_y))
    }

    fn update_visible(&mut self) {
        if self.status != Status::Ready || self.layout.count() == 0 || self.viewport_height <= 0.0 {
            self.pages.reset();
            return;
        }
        let range = self.layout.range(
            self.content_y - self.viewport_height / 2.0,
            self.content_y + self.viewport_height * 1.5,
        );
        self.pages.set_range(range);
        if let Some((first, last)) = range {
            self.load_links(first as i32 + 1, last as i32 + 1);
        }
    }

    fn update_current_page(&mut self) {
        let max_y = self.layout.content_size().height - self.viewport_height;
        let at_end = max_y > 0.0 && self.content_y >= max_y - 0.5;
        let y = if at_end {
            self.content_y + self.viewport_height - 1.0
        } else {
            self.content_y + 0.4 * self.viewport_height
        };
        let index = if self.status == Status::Ready {
            self.layout.index_at_y(y)
        } else {
            None
        };
        let page = match index {
            Some(_) if self.pinned_page > 0 => self.pinned_page,
            Some(i) => i as i32 + 1,
            None => 0,
        };
        if page == self.current_page {
            return;
        }
        self.current_page = page;
        self.events.push(ViewModelEvent::CurrentPageChanged);
    }

    fn apply_scale(&mut self, scale: f64, viewport_point: Point, fit: bool) -> Point {
        if self.layout.count() == 0 {
            self.fit_width = fit;
            let next = if fit {
                self.layout.fit_width_scale()
            } else {
                scale
            };
            self.layout.set_scale(next);
            self.emit_layout_changed();
            return Point::default();
        }
        let content_point = Point::new(
            self.content_x + viewport_point.x,
            self.content_y + viewport_point.y,
        );
        let anchor = self.layout.anchor_at(content_point);
        self.fit_width = fit;
        let next = if fit {
            self.layout.fit_width_scale()
        } else {
            scale
        };
        self.layout.set_scale(next);
        let point = self.layout.point_of(anchor);
        let at = self.clamped_position(point - viewport_point);
        self.content_x = at.x;
        self.content_y = at.y;
        self.emit_layout_changed();
        self.pages.geometry_changed();
        self.update_visible();
        self.update_current_page();
        self.settle_timer_active = true;
        at
    }

    fn apply_spread(&mut self, two_pages: bool, cover_alone: bool) {
        if two_pages == self.layout.two_pages() && cover_alone == self.layout.cover_alone() {
            return;
        }
        let page = self.current_page;
        self.layout.set_spread(two_pages, cover_alone);
        if self.fit_width {
            let fit = self.layout.fit_width_scale();
            self.layout.set_scale(fit);
        }
        self.events.push(ViewModelEvent::SpreadChanged);
        self.emit_layout_changed();
        self.pages.geometry_changed();
        if self.status == Status::Ready && page > 0 {
            let at = self.position_for_page(page, 0.0);
            self.content_x = at.x;
            self.content_y = at.y;
            self.events
                .push(ViewModelEvent::MoveViewport { x: at.x, y: at.y });
            self.update_visible();
            self.pin_page(page);
            self.settle_timer_active = true;
        } else {
            self.update_visible();
            self.update_current_page();
        }
    }

    fn cancel_search(&mut self) {
        if let Some(flag) = &self.search_cancel {
            flag.store(true, Ordering::Release);
        }
        self.search_cancel = None;
        self.search_job += 1;
        self.searching = false;
    }

    fn start_search(&mut self) {
        self.search_timer_active = false;
        self.cancel_search();
        self.hits.clear();
        self.current_hit = None;
        self.hits_capped = false;
        self.textless = false;
        self.searched_pages = 0;
        self.hit_revision += 1;
        let query = self.search_text.trim().to_owned();
        self.searched_text = query.clone();
        if !self.search_available
            || query.is_empty()
            || self.status != Status::Ready
            || self.layout.count() == 0
        {
            self.events.push(ViewModelEvent::SearchChanged);
            return;
        }
        self.searching = true;
        let job = self.search_job;
        let cancel = Arc::new(AtomicBool::new(false));
        self.search_cancel = Some(Arc::clone(&cancel));
        let count = self.layout.count() as i32;
        let start = self.current_page.clamp(1, count);
        self.events.push(ViewModelEvent::SearchChanged);
        self.jobs.push(ViewJob {
            priority: RenderPriority::Search,
            kind: ViewJobKind::Search {
                job,
                source: self.current_source(),
                query,
                count,
                start,
                cancel,
                ocr: self.ocr_lookup.clone(),
            },
        });
    }

    fn search_batch(
        &mut self,
        job: i32,
        hits: Vec<Hit>,
        searched: i32,
        saw_text: bool,
        done: bool,
        capped: bool,
    ) {
        if job != self.search_job {
            return;
        }
        for hit in hits {
            let at = self
                .hits
                .partition_point(|h| (h.page, h.start) <= (hit.page, hit.start));
            self.hits.insert(at, hit);
        }
        self.searched_pages = searched;
        if done {
            self.searching = false;
            self.hits_capped = capped;
            self.textless = !saw_text && searched >= self.layout.count() as i32;
            self.search_cancel = None;
        }
        let show = self.current_hit.is_none() && !self.hits.is_empty();
        if show {
            let chosen = self
                .hits
                .iter()
                .find(|h| h.page >= self.current_page)
                .unwrap_or(&self.hits[0]);
            self.current_hit_page = chosen.page;
            self.current_hit_start = chosen.start;
        }
        if !self.hits.is_empty() {
            let idx = self
                .hits
                .iter()
                .position(|h| h.page == self.current_hit_page && h.start == self.current_hit_start)
                .unwrap_or(0);
            self.current_hit = Some(idx);
        }
        self.hit_revision += 1;
        self.events.push(ViewModelEvent::SearchChanged);
        if show
            && let Some(idx) = self.current_hit
            && let Some(at) = self.position_for_hit(idx)
            && at.x.is_finite()
        {
            self.content_x = at.x;
            self.content_y = at.y;
            self.update_visible();
            self.update_current_page();
            self.events
                .push(ViewModelEvent::MoveViewport { x: at.x, y: at.y });
        }
    }

    fn position_for_hit(&self, index: usize) -> Option<Point> {
        let hit = self.hits.get(index)?;
        if hit.page < 1 {
            return None;
        }
        let page = self.layout.rect((hit.page - 1) as usize);
        if page.is_null() {
            return None;
        }
        let mut bounds = Rect::default();
        for &r in &hit.rects {
            bounds = bounds.united(&Rect::new(
                page.x + r.x * page.width(),
                page.y + r.y * page.height(),
                r.width() * page.width(),
                r.height() * page.height(),
            ));
        }
        if bounds.is_null() {
            bounds = Rect::new(page.x, page.y, page.width(), 1.0);
        }
        let x = if self.layout.content_size().width > self.viewport_width {
            bounds.center().x - self.viewport_width / 2.0
        } else {
            0.0
        };
        Some(self.clamped_position(Point::new(x, bounds.top() - self.viewport_height * 0.3)))
    }

    fn start_selection(&mut self, page: i32, request: SelectRequest) {
        if !self.selection_available
            || self.status != Status::Ready
            || page < 1
            || page > self.layout.count() as i32
        {
            return;
        }
        self.select_job += 1;
        let job = self.select_job;
        self.latest_select_job.store(job, Ordering::Release);
        self.jobs.push(ViewJob {
            priority: RenderPriority::Selection,
            kind: ViewJobKind::Select {
                job,
                source: self.current_source(),
                request,
                latest: Arc::clone(&self.latest_select_job),
            },
        });
    }

    fn selection_arrived(&mut self, job: i32, page: i32, text: String, rects: Vec<Rect>) {
        if job != self.select_job {
            return;
        }
        let empty = text.is_empty();
        self.selected_text = text;
        self.selection_page = if empty { 0 } else { page };
        self.selection_rects = if empty { Vec::new() } else { rects };
        self.selection_revision += 1;
        self.emit_selection_changed();
    }

    fn load_outline(&mut self) {
        let Some(cancel) = &self.open_cancel else {
            return;
        };
        self.jobs.push(ViewJob {
            priority: RenderPriority::Outline,
            kind: ViewJobKind::LoadOutline {
                generation: self.generation,
                source: self.current_source(),
                laid: self.layout.count() as i32,
                cancel: Arc::clone(cancel),
            },
        });
    }

    fn load_links(&mut self, first: i32, last: i32) {
        if self.status != Status::Ready {
            return;
        }
        let max_page = self.layout.count() as i32;
        let lo = first.max(1);
        let hi = last.min(max_page);
        let mut wanted = Vec::new();
        for page in lo..=hi {
            if !self.links_asked.contains(&page) {
                wanted.push(page);
            }
        }
        if wanted.is_empty() {
            return;
        }
        if self.links_asked.len() + wanted.len() > Self::MAX_LINK_PAGES {
            self.links_asked.retain(|&p| {
                let keep = (first - 8..=last + 8).contains(&p);
                if !keep {
                    self.links.remove(&p);
                }
                keep
            });
        }
        for &page in &wanted {
            self.links_asked.insert(page);
        }
        let Some(cancel) = &self.open_cancel else {
            return;
        };
        self.jobs.push(ViewJob {
            priority: RenderPriority::Links,
            kind: ViewJobKind::LoadLinks {
                generation: self.generation,
                source: self.current_source(),
                laid: max_page,
                wanted,
                cancel: Arc::clone(cancel),
            },
        });
    }

    fn links_arrived(&mut self, generation: i32, page: i32, links: Vec<LinkEntry>) {
        if generation != self.generation || !self.links_asked.contains(&page) {
            return;
        }
        self.links.insert(page, links);
        self.link_revision += 1;
        self.events.push(ViewModelEvent::LinksChanged);
    }
}
