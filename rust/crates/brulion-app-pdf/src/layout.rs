//! Exact page layout of the PDF viewer (`src/app/pdf/pdflayout.h` / `pdflayout.cpp`).
//!
//! Pages are laid out one under another — or two side by side (`set_spread`: pages 1–2, 3–4, …;
//! with `cover_alone` 1, 2–3, 4–5, …, as a printed book opens) — each at its own size multiplied
//! by the scale, each row centred when narrower than the viewport, pages aligned to the top of
//! their row, with margins around the content and a gap between rows and between paired pages.
//!
//! Binary search locates the row at a given `y`, so 20 000 pages lay out and query rapidly.

use brulion_qt::geom::{Point, Rect, Size, qmax, qmin};

/// A point of the content expressed as a page index and fractions of that page (zoom anchoring).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Anchor {
    /// 0-based page index, or `None` when the layout has no pages.
    pub index: Option<usize>,
    pub fx: f64,
    pub fy: f64,
}

#[derive(Debug, Clone, Copy, Default)]
struct Row {
    first: usize,
    count: usize,
    top: f64,
    width: f64,
    height: f64,
}

fn is_valid_size(points: Size) -> bool {
    points.width.is_finite()
        && points.height.is_finite()
        && points.width > 0.0
        && points.height > 0.0
}

/// Pure vertical / two-up page layout (`brulion::pdfview::PdfPageLayout`).
#[derive(Debug, Clone)]
pub struct PdfPageLayout {
    points: Vec<Size>,
    rows: Vec<Row>,
    row_of: Vec<usize>,
    widest_single: f64,
    widest_pair: f64,
    height: f64,
    two_pages: bool,
    cover_alone: bool,
    viewport_width: f64,
    margin: f64,
    gap: f64,
    max_fit_width: f64,
    scale: f64,
}

impl Default for PdfPageLayout {
    fn default() -> Self {
        Self::new()
    }
}

impl PdfPageLayout {
    /// "100 %" is the page's physical size: 1 pt = 1/72 in, 1 logical px = 1/96 in.
    pub const POINTS_TO_LOGICAL: f64 = 96.0 / 72.0;
    pub const MIN_SCALE: f64 = 0.1 * Self::POINTS_TO_LOGICAL;
    pub const MAX_SCALE: f64 = 8.0 * Self::POINTS_TO_LOGICAL;
    /// Hostile pages (`1e6 × 0.001 pt`): `height / width` clamped to `[1/MAX_ASPECT, MAX_ASPECT]`.
    pub const MAX_ASPECT: f64 = 32.0;
    /// Fallback size for a page whose size is unknown and for a PDF without any valid size: A4.
    pub const DEFAULT_PAGE: Size = Size::new(595.28, 841.89);

    pub fn new() -> Self {
        Self {
            points: Vec::new(),
            rows: Vec::new(),
            row_of: Vec::new(),
            widest_single: 0.0,
            widest_pair: 0.0,
            height: 0.0,
            two_pages: false,
            cover_alone: false,
            viewport_width: 0.0,
            margin: 0.0,
            gap: 0.0,
            max_fit_width: 1e9,
            scale: Self::POINTS_TO_LOGICAL,
        }
    }

    fn sane(points: Size, fallback: Size) -> Size {
        let w = points.width;
        let h = points.height;
        if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
            return fallback;
        }
        // Clamp aspect ratio while keeping the longer side.
        if h / w > Self::MAX_ASPECT {
            return Size::new(h / Self::MAX_ASPECT, h);
        }
        if w / h > Self::MAX_ASPECT {
            return Size::new(w, w / Self::MAX_ASPECT);
        }
        points
    }

    /// Sets every page's size in points. Invalid, non-positive, or non-finite sizes take the first
    /// valid size (else A4); every size's aspect ratio is clamped.
    pub fn set_pages(&mut self, points: &[Size]) {
        let fallback = points
            .iter()
            .copied()
            .find(|&p| is_valid_size(p))
            .map_or(Self::DEFAULT_PAGE, |p| Self::sane(p, Self::DEFAULT_PAGE));
        self.points.clear();
        self.points.reserve(points.len());
        for &p in points {
            self.points.push(Self::sane(p, fallback));
        }
        self.relayout();
    }

    /// Updates one page's size once known later; pages after it shift.
    pub fn set_page_size(&mut self, index: usize, points: Size) {
        if index >= self.points.len() {
            return;
        }
        let fallback = self.points[index];
        self.points[index] = Self::sane(points, fallback);
        self.relayout();
    }

    /// Updates pages `[from, from + points.len())` in a single layout pass. Returns `false` if no
    /// page changed.
    pub fn set_page_sizes(&mut self, from: usize, points: &[Size]) -> bool {
        let mut changed = false;
        for (i, &p) in points.iter().enumerate() {
            let Some(index) = from.checked_add(i) else {
                continue;
            };
            if index >= self.points.len() {
                continue;
            }
            let s = Self::sane(p, self.points[index]);
            if s != self.points[index] {
                self.points[index] = s;
                changed = true;
            }
        }
        if changed {
            self.relayout();
        }
        changed
    }

    pub fn set_geometry(&mut self, viewport_width: f64, margin: f64, gap: f64, max_fit_width: f64) {
        self.viewport_width = qmax(0.0, viewport_width);
        self.margin = qmax(0.0, margin);
        self.gap = qmax(0.0, gap);
        self.max_fit_width = if max_fit_width > 0.0 {
            max_fit_width
        } else {
            1e9
        };
        self.relayout();
    }

    /// Enables or disables two-up spread layout (`cover_alone`: page 1 alone in row 0).
    pub fn set_spread(&mut self, two_pages: bool, cover_alone: bool) {
        if two_pages == self.two_pages && cover_alone == self.cover_alone {
            return;
        }
        self.two_pages = two_pages;
        self.cover_alone = cover_alone;
        self.relayout();
    }

    pub fn two_pages(&self) -> bool {
        self.two_pages
    }

    pub fn cover_alone(&self) -> bool {
        self.cover_alone
    }

    /// Scale making the widest row (its pages plus the pair gap) `min(viewport_width - 2*margin, max_fit_width)` wide.
    pub fn fit_width_scale(&self) -> f64 {
        if self.widest_single <= 0.0 && self.widest_pair <= 0.0 {
            return Self::POINTS_TO_LOGICAL;
        }
        let width = qmin(self.viewport_width - 2.0 * self.margin, self.max_fit_width);
        let mut scale = f64::INFINITY;
        if self.widest_single > 0.0 {
            scale = width / self.widest_single;
        }
        if self.widest_pair > 0.0 {
            scale = qmin(scale, (width - self.gap) / self.widest_pair);
        }
        scale.clamp(Self::MIN_SCALE, Self::MAX_SCALE)
    }

    /// Sets scale clamped to `[MIN_SCALE, MAX_SCALE]`; non-finite values are ignored.
    pub fn set_scale(&mut self, scale: f64) {
        if !scale.is_finite() {
            return;
        }
        self.scale = scale.clamp(Self::MIN_SCALE, Self::MAX_SCALE);
        self.relayout();
    }

    pub fn scale(&self) -> f64 {
        self.scale
    }

    pub fn count(&self) -> usize {
        self.points.len()
    }

    /// Clamped size of page `index` in points, or `None` when out of range.
    pub fn page_points(&self, index: usize) -> Option<Size> {
        self.points.get(index).copied()
    }

    /// Row index of 0-based page `index`, or `None` when out of range.
    pub fn row_of(&self, index: usize) -> Option<usize> {
        self.row_of.get(index).copied()
    }

    /// First 0-based page of `row`, or `None` when out of range.
    pub fn first_of_row(&self, row: usize) -> Option<usize> {
        self.rows.get(row).map(|r| r.first)
    }

    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    /// Rectangle of 0-based page `index` in content coordinates, or a null [`Rect`] when out of range.
    pub fn rect(&self, index: usize) -> Rect {
        let Some(&pts) = self.points.get(index) else {
            return Rect::default();
        };
        let row = self.rows[self.row_of[index]];
        let w = pts.width * self.scale;
        let h = pts.height * self.scale;
        let row_width = row.width * self.scale + if row.count == 2 { self.gap } else { 0.0 };
        let mut x = (self.content_size().width - row_width) / 2.0;
        if index > row.first {
            x += self.points[row.first].width * self.scale + self.gap;
        }
        Rect::new(x, row.top, w, h)
    }

    /// Total content size (pages and margins, width at least `viewport_width`).
    pub fn content_size(&self) -> Size {
        if self.points.is_empty() {
            return Size::new(self.viewport_width, 0.0);
        }
        let pair_w = if self.widest_pair > 0.0 {
            self.widest_pair * self.scale + self.gap
        } else {
            0.0
        };
        let widest = qmax(self.widest_single * self.scale, pair_w);
        Size::new(
            qmax(self.viewport_width, widest + 2.0 * self.margin),
            self.height,
        )
    }

    fn row_at(&self, y: f64) -> Option<usize> {
        if self.rows.is_empty() {
            return None;
        }
        // First row whose top > y (matches std::ranges::upper_bound).
        let idx = self.rows.partition_point(|r| r.top <= y);
        if idx == 0 {
            return Some(0);
        }
        let r = idx - 1;
        let bottom = self.rows[r].top + self.rows[r].height * self.scale;
        if y > bottom && r + 1 < self.rows.len() {
            Some(r + 1)
        } else {
            Some(r)
        }
    }

    /// 0-based page at vertical coordinate `y` (first page of its row in spread mode; in a gap the
    /// next row's; before the first -> 0; after the last -> last row's first; `None` if empty).
    pub fn index_at_y(&self, y: f64) -> Option<usize> {
        let r = self.row_at(y)?;
        Some(self.rows[r].first)
    }

    /// 0-based page at content `point`: in a two-page row, the one under `point.x` (split at the
    /// middle of the gap).
    pub fn index_at_point(&self, content: Point) -> Option<usize> {
        let r = self.row_at(content.y)?;
        let row = self.rows[r];
        if row.count == 1 {
            return Some(row.first);
        }
        let second = self.rect(row.first + 1);
        if content.x >= second.left() - self.gap / 2.0 {
            Some(row.first + 1)
        } else {
            Some(row.first)
        }
    }

    /// First and last 0-based page indices (inclusive) of rows intersecting `[y0, y1]`, or `None`.
    pub fn range(&self, y0: f64, y1: f64) -> Option<(usize, usize)> {
        if self.rows.is_empty() || y1 < y0 {
            return None;
        }
        let first = self.row_at(y0)?;
        let mut last = self.row_at(y1)?;
        // row_at gives the next row in a gap: y1 in the gap after `last - 1` does not reach `last`.
        if last > first && self.rows[last].top > y1 {
            last -= 1;
        }
        let top = self.rows[first];
        if top.top + top.height * self.scale < y0 || top.top > y1 {
            return None;
        }
        let bottom = self.rows[first.max(last)];
        Some((top.first, bottom.first + bottom.count - 1))
    }

    /// Encodes `content` as an [`Anchor`] relative to the page under it.
    pub fn anchor_at(&self, content: Point) -> Anchor {
        let Some(index) = self.index_at_point(content) else {
            return Anchor::default();
        };
        let r = self.rect(index);
        Anchor {
            index: Some(index),
            fx: if r.width() > 0.0 {
                (content.x - r.x) / r.width()
            } else {
                0.0
            },
            fy: if r.height() > 0.0 {
                (content.y - r.y) / r.height()
            } else {
                0.0
            },
        }
    }

    /// Resolves `anchor` back to content coordinates (zero point if out of range or `None`).
    pub fn point_of(&self, anchor: Anchor) -> Point {
        let Some(index) = anchor.index else {
            return Point::default();
        };
        if index >= self.points.len() {
            return Point::default();
        }
        let r = self.rect(index);
        Point::new(r.x + anchor.fx * r.width(), r.y + anchor.fy * r.height())
    }

    fn relayout(&mut self) {
        self.rows.clear();
        self.row_of.resize(self.points.len(), 0);
        self.widest_single = 0.0;
        self.widest_pair = 0.0;
        let mut y = self.margin;
        let mut i = 0;
        while i < self.points.len() {
            let count =
                if self.two_pages && !(self.cover_alone && i == 0) && i + 1 < self.points.len() {
                    2
                } else {
                    1
                };
            let mut row = Row {
                first: i,
                count,
                top: y,
                width: 0.0,
                height: 0.0,
            };
            let row_idx = self.rows.len();
            for (&pt, row_slot) in self.points[i..i + count]
                .iter()
                .zip(&mut self.row_of[i..i + count])
            {
                row.width += pt.width;
                row.height = qmax(row.height, pt.height);
                *row_slot = row_idx;
            }
            y += row.height * self.scale + self.gap;
            if count == 2 {
                self.widest_pair = qmax(self.widest_pair, row.width);
            } else {
                self.widest_single = qmax(self.widest_single, row.width);
            }
            self.rows.push(row);
            i += count;
        }
        self.height = if self.rows.is_empty() {
            0.0
        } else {
            y - self.gap + self.margin
        };
    }
}
