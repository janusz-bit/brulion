//! An anti-aliased outline rasterizer (`src/atrament/base/coverage.h`; signed-area accumulation,
//! after font-rs): glyph outlines and filled paths become 8-bit coverage. Lines add the area they
//! cover to a buffer of floats, one row of `width + 2` cells per pixel row; a prefix sum along each
//! row gives the coverage. The non-zero winding rule, approximated as min(|winding area|, 1) —
//! exact for outlines whose contours do not overlap with opposite directions, which holds for fonts
//! and Atrament's paths. The even-odd rule as |winding area| folded into a triangle wave of period
//! 2: 0 → 1 → 0 as the winding goes 0 → 1 → 2, so an edge's anti-aliasing is as non-zero's.
//!
//! Coordinates are in pixels of the target, y down; anything outside [0, width] × [0, height] is
//! clipped (left of 0 it still counts for the pixels to its right).

use crate::geometry::{Point, fclamp, fmax, fmin};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FillRule {
    #[default]
    NonZero,
    EvenOdd,
}

#[derive(Clone, Debug)]
pub struct CoverageRasterizer {
    width: usize,
    height: usize,
    stride: usize,
    cells: Vec<f32>,
    start: Point,
    current: Point,
    open: bool,
    tolerance: f32,
    rule: FillRule,
}

impl Default for CoverageRasterizer {
    fn default() -> Self {
        CoverageRasterizer {
            width: 0,
            height: 0,
            stride: 2,
            cells: Vec::new(),
            start: Point::default(),
            current: Point::default(),
            open: false,
            tolerance: 0.05,
            rule: FillRule::NonZero,
        }
    }
}

impl CoverageRasterizer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self, width: i32, height: i32) {
        self.width = width.max(0) as usize;
        self.height = height.max(0) as usize;
        self.stride = self.width + 2;
        self.cells.clear();
        self.cells.resize(self.stride * self.height, 0.0);
        self.open = false;
    }
    pub fn width(&self) -> i32 {
        self.width as i32
    }
    pub fn height(&self) -> i32 {
        self.height as i32
    }

    /// Curve flattening tolerance in pixels (default 0.05).
    pub fn set_tolerance(&mut self, tolerance: f32) {
        self.tolerance = tolerance;
    }
    /// How the winding becomes coverage (default non-zero); kept across reset().
    pub fn set_fill_rule(&mut self, rule: FillRule) {
        self.rule = rule;
    }

    pub fn move_to(&mut self, p: Point) {
        self.close();
        self.start = p;
        self.current = p;
        self.open = true;
    }

    pub fn line_to(&mut self, p: Point) {
        if !self.open {
            self.move_to(p);
            return;
        }
        self.add_line(self.current, p);
        self.current = p;
    }

    pub fn quad_to(&mut self, c: Point, p: Point) {
        if !self.open {
            self.move_to(self.current);
        }
        let p0 = self.current;
        // Segments from the curve's deviation: dd = |p0 - 2c + p| bounds the distance to the chord.
        let d = p0 - c * 2.0 + p;
        let dd = (d.x * d.x + d.y * d.y).sqrt();
        let n = ((dd / (4.0 * self.tolerance)).sqrt().ceil() as i32).clamp(1, 64);
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let mt = 1.0 - t;
            self.line_to(p0 * (mt * mt) + c * (2.0 * mt * t) + p * (t * t));
        }
    }

    pub fn cubic_to(&mut self, c1: Point, c2: Point, p: Point) {
        if !self.open {
            self.move_to(self.current);
        }
        let p0 = self.current;
        let d1 = p0 - c1 * 2.0 + c2;
        let d2 = c1 - c2 * 2.0 + p;
        let dd = fmax(
            (d1.x * d1.x + d1.y * d1.y).sqrt(),
            (d2.x * d2.x + d2.y * d2.y).sqrt(),
        );
        let n = ((dd * 3.0 / (4.0 * self.tolerance)).sqrt().ceil() as i32).clamp(1, 96);
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let mt = 1.0 - t;
            self.line_to(
                p0 * (mt * mt * mt)
                    + c1 * (3.0 * mt * mt * t)
                    + c2 * (3.0 * mt * t * t)
                    + p * (t * t * t),
            );
        }
    }

    /// Closes the current contour with a line back to its start (move_to and the end close too).
    pub fn close(&mut self) {
        if self.open && self.current != self.start {
            self.add_line(self.current, self.start);
        }
        self.current = self.start;
        self.open = false;
    }

    fn add_line(&mut self, mut p0: Point, mut p1: Point) {
        if self.height == 0 || (p0.y - p1.y).abs() <= 1e-6 {
            return;
        }
        let mut dir = 1.0f32;
        if p0.y > p1.y {
            std::mem::swap(&mut p0, &mut p1);
            dir = -1.0;
        }
        let h = self.height as f32;
        if p1.y <= 0.0 || p0.y >= h {
            return;
        }
        let dxdy = (p1.x - p0.x) / (p1.y - p0.y);
        let mut x = p0.x;
        let mut y_top = p0.y;
        if y_top < 0.0 {
            x -= y_top * dxdy;
            y_top = 0.0;
        }
        let y_bottom = fmin(p1.y, h);
        let max_x = self.width as f32;
        let y_start = y_top.floor() as i32;
        let y_end = y_bottom.ceil() as i32;
        for y in y_start..y_end {
            let row = &mut self.cells[y as usize * self.stride..(y as usize + 1) * self.stride];
            let dy = fmin((y + 1) as f32, y_bottom) - fmax(y as f32, y_top);
            let x_next = x + dxdy * dy;
            let d = dy * dir;
            // Clipped to [0, width]: what lies left of 0 covers the whole row to its right anyway.
            add_span(
                row,
                fclamp(fmin(x, x_next), 0.0, max_x),
                fclamp(fmax(x, x_next), 0.0, max_x),
                d,
            );
            x = x_next;
        }
    }

    /// Coverage 0–255 into `out` (`stride` bytes per row, at least width).
    pub fn accumulate_bytes(&self, out: &mut [u8], stride: usize) {
        self.for_each_coverage(|x, y, c| out[y * stride + x] = (c * 255.0 + 0.5) as u8);
    }

    /// The same, as floats in [0, 1] (width × height, row by row).
    pub fn accumulate(&self, out: &mut Vec<f32>) {
        out.clear();
        out.resize(self.width * self.height, 0.0);
        let w = self.width;
        self.for_each_coverage(|x, y, c| out[y * w + x] = c);
    }

    fn for_each_coverage(&self, mut put: impl FnMut(usize, usize, f32)) {
        for y in 0..self.height {
            let row = &self.cells[y * self.stride..y * self.stride + self.width];
            let mut acc = 0.0f32;
            for (x, cell) in row.iter().enumerate() {
                acc += *cell;
                put(x, y, coverage_of(acc, self.rule));
            }
        }
    }
}

/// One row's part of a line from x0 to x1 (x0 <= x1, inside [0, width]) covering `d` of its height
/// (signed): the area each cell gains, so that the row's prefix sum is the coverage.
#[inline]
fn add_span(row: &mut [f32], x0: f32, x1: f32, d: f32) {
    let x0floor = x0.floor();
    let x0i = x0floor as usize;
    let x1ceil = x1.ceil();
    let x1i = x1ceil as usize;
    if x1i <= x0i + 1 {
        let xmf = 0.5 * (x0 + x1) - x0floor;
        row[x0i] += d - d * xmf;
        row[x0i + 1] += d * xmf;
        return;
    }
    let s = 1.0 / (x1 - x0);
    let x0f = x0 - x0floor;
    let a0 = 0.5 * s * (1.0 - x0f) * (1.0 - x0f);
    let x1f = x1 - x1ceil + 1.0;
    let am = 0.5 * s * x1f * x1f;
    row[x0i] += d * a0;
    if x1i == x0i + 2 {
        row[x0i + 1] += d * (1.0 - a0 - am);
    } else {
        let a1 = s * (1.5 - x0f);
        row[x0i + 1] += d * (a1 - a0);
        for cell in &mut row[x0i + 2..x1i - 1] {
            *cell += d * s;
        }
        let a2 = a1 + (x1i - x0i - 3) as f32 * s;
        row[x1i - 1] += d * (1.0 - a2 - am);
    }
    row[x1i] += d * am;
}

/// A pixel's coverage from the winding area accumulated up to it.
#[inline]
fn coverage_of(winding: f32, rule: FillRule) -> f32 {
    let w = winding.abs();
    if rule == FillRule::NonZero {
        return fmin(w, 1.0);
    }
    let folded = w % 2.0;
    fmin(folded, 2.0 - folded)
}
