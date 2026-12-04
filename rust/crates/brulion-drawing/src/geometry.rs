//! The look and the hit tests of the elements of a drawing (`drawing/geometry.h`): one
//! description of what every element draws — the SVG writer turns it into paths, the app into
//! its painter's — and the tests the editor's tools ask (a tap, the eraser, the lasso). Every
//! element is drawn clean (Excalidraw's roughness 0): see the C++ header for each kind.

use std::f64::consts::PI;

use crate::geom::{Line, Point, Rect, Size, qmax, qmin};
use crate::model::*;
use crate::number::format_number;
use crate::stroke::{outline_options, stroke_outline};

/// `int(v)` as x86-64 converts it (`cvttsd2si`): truncated, and `i32::MIN` for NaN or a value
/// beyond `int` (where C++ has no defined result, the C++ module gets this one).
pub(crate) fn x86_i32(v: f64) -> i32 {
    if v.is_nan() || v >= 2_147_483_648.0 || v <= -2_147_483_649.0 {
        i32::MIN
    } else {
        v as i32
    }
}

const KAPPA: f64 = 0.5522847498; // a quarter circle as a cubic Bézier
const HATCH_ANGLE: f64 = -41.0 * PI / 180.0;

/// One step of a path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathOp {
    Move(Point),
    Line(Point),
    /// Control, end.
    Quad(Point, Point),
    /// Two controls, end.
    Cubic(Point, Point, Point),
    Close,
}

pub type Path = Vec<PathOp>;

/// What an element draws, in scene coordinates with its rotation applied, in painting order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ElementShape {
    pub area: Path,
    pub hatch: Vec<Line>,
    pub hatch_width: f64,
    pub ink: Path,
    pub outline: Path,
    pub heads: Vec<Path>,
    pub head_filled: Vec<bool>,
    /// Everything it draws; null for a freehand line without points.
    pub bounds: Rect,
}

/// The most hatch lines one element draws (both directions together).
pub const MAX_HATCH_LINES: usize = 2000;
/// The most hatch lines a drawing draws.
pub const DRAWING_HATCH_LINES: usize = 200_000;

fn pointsf_rect(points: &[Point]) -> Rect {
    let Some(first) = points.first() else {
        return Rect::default();
    };
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (first.x, first.x, first.y, first.y);
    for p in points {
        min_x = qmin(min_x, p.x);
        max_x = qmax(max_x, p.x);
        min_y = qmin(min_y, p.y);
        max_y = qmax(max_y, p.y);
    }
    Rect::from_points(Point::new(min_x, min_y), Point::new(max_x, max_y))
}

/// "transparent", "none" or nothing (white space aside).
pub(crate) fn transparent(color: &str) -> bool {
    let c = qt_trimmed(color);
    c.is_empty() || c == "transparent" || c == "none"
}

fn distance(a: Point, b: Point) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

fn point_segment(p: Point, s: Point, e: Point) -> f64 {
    let se = e - s;
    let len2 = se.dot(se);
    let mut t = if len2 > 0.0 {
        (p - s).dot(se) / len2
    } else {
        0.0
    };
    t = qclamp(t, 0.0, 1.0);
    distance(p, s + se * t)
}

/// Excalidraw's getCornerRadius for a side `x`.
fn radius_for(x: f64, roundness: i32) -> f64 {
    match roundness {
        1 | 2 => x * 0.25,
        3 => {
            if x <= 128.0 {
                x * 0.25
            } else {
                32.0
            }
        }
        _ => 0.0,
    }
}

fn polygon_path(points: &[Point], close: bool) -> Path {
    let mut p: Path = points
        .iter()
        .enumerate()
        .map(|(i, &q)| {
            if i == 0 {
                PathOp::Move(q)
            } else {
                PathOp::Line(q)
            }
        })
        .collect();
    if close && !points.is_empty() {
        p.push(PathOp::Close);
    }
    p
}

fn box_corners(r: &Rect) -> Vec<Point> {
    vec![
        r.top_left(),
        r.top_right(),
        r.bottom_right(),
        r.bottom_left(),
    ]
}

fn closed_polygon(e: &Element) -> bool {
    e.polygon && e.r#type == ElementType::Line && e.points.len() >= 3
}

fn rounded_polygon(corners: &[Point], radius: f64) -> Path {
    let n = corners.len();
    if n < 3 {
        return polygon_path(corners, true);
    }
    let towards = |from: Point, to: Point| {
        let len = distance(from, to);
        if len > 0.0 {
            from + (to - from) * (qmin(radius, len / 2.0) / len)
        } else {
            from
        }
    };
    let mut p = Path::new();
    for i in 0..n {
        let c = corners[i];
        let a = towards(c, corners[(i + n - 1) % n]);
        p.push(if i == 0 {
            PathOp::Move(a)
        } else {
            PathOp::Line(a)
        });
        p.push(PathOp::Quad(c, towards(c, corners[(i + 1) % n])));
    }
    p.push(PathOp::Close);
    p
}

fn rectangle_path(r: &Rect, radius: f64) -> Path {
    if radius <= 0.0 {
        return polygon_path(&box_corners(r), true);
    }
    let (x, y, w, h) = (r.x, r.y, r.w, r.h);
    let k = qmin(qmin(radius, w / 2.0), h / 2.0);
    vec![
        PathOp::Move(Point::new(x + k, y)),
        PathOp::Line(Point::new(x + w - k, y)),
        PathOp::Quad(Point::new(x + w, y), Point::new(x + w, y + k)),
        PathOp::Line(Point::new(x + w, y + h - k)),
        PathOp::Quad(Point::new(x + w, y + h), Point::new(x + w - k, y + h)),
        PathOp::Line(Point::new(x + k, y + h)),
        PathOp::Quad(Point::new(x, y + h), Point::new(x, y + h - k)),
        PathOp::Line(Point::new(x, y + k)),
        PathOp::Quad(Point::new(x, y), Point::new(x + k, y)),
        PathOp::Close,
    ]
}

fn ellipse_path(r: &Rect) -> Path {
    let c = r.center();
    let (cx, cy) = (c.x, c.y);
    let (rx, ry) = (r.w / 2.0, r.h / 2.0);
    let (kx, ky) = (rx * KAPPA, ry * KAPPA);
    vec![
        PathOp::Move(Point::new(cx + rx, cy)),
        PathOp::Cubic(
            Point::new(cx + rx, cy + ky),
            Point::new(cx + kx, cy + ry),
            Point::new(cx, cy + ry),
        ),
        PathOp::Cubic(
            Point::new(cx - kx, cy + ry),
            Point::new(cx - rx, cy + ky),
            Point::new(cx - rx, cy),
        ),
        PathOp::Cubic(
            Point::new(cx - rx, cy - ky),
            Point::new(cx - kx, cy - ry),
            Point::new(cx, cy - ry),
        ),
        PathOp::Cubic(
            Point::new(cx + kx, cy - ry),
            Point::new(cx + rx, cy - ky),
            Point::new(cx + rx, cy),
        ),
        PathOp::Close,
    ]
}

fn diamond_corners(r: &Rect) -> Vec<Point> {
    let c = r.center();
    vec![
        Point::new(c.x, r.top()),
        Point::new(r.right(), c.y),
        Point::new(c.x, r.bottom()),
        Point::new(r.left(), c.y),
    ]
}

fn diamond_path(e: &Element) -> Path {
    let corners = diamond_corners(&e.r#box);
    if e.roundness == 0 {
        return polygon_path(&corners, true);
    }
    let kind = if e.roundness == 3 { 2 } else { e.roundness };
    let v = radius_for(e.r#box.w / 2.0, kind);
    let h = radius_for(e.r#box.h / 2.0, kind);
    rounded_polygon(&corners, qmin(v, h))
}

fn points_of(e: &Element) -> Vec<Point> {
    e.points.iter().map(point_of).collect()
}

fn linear_path(e: &Element) -> Path {
    let mut pts = points_of(e);
    let closed = closed_polygon(e);
    if pts.len() < 3 || e.roundness == 0 || e.elbowed {
        return polygon_path(&pts, closed);
    }
    if closed && pts.len() > 3 && pts[0] == pts[pts.len() - 1] {
        pts.pop();
    }
    let mut p = vec![PathOp::Move(pts[0])];
    let n = pts.len() as isize;
    let at = |i: isize| -> Point {
        if closed {
            pts[((i + n) % n) as usize]
        } else {
            pts[i.clamp(0, n - 1) as usize]
        }
    };
    let segments = if closed { n } else { n - 1 };
    for i in 0..segments {
        let (p0, p1, p2, p3) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        p.push(PathOp::Cubic(
            p1 + (p2 - p0) / 6.0,
            p2 - (p3 - p1) / 6.0,
            p2,
        ));
    }
    if closed {
        p.push(PathOp::Close);
    }
    p
}

fn outline_path_of(outline: &[(f64, f64)]) -> Path {
    let mut p = Path::new();
    let Some(&first) = outline.first() else {
        return p;
    };
    let first = Point::new(first.0, first.1);
    p.reserve(outline.len() + 3);
    p.push(PathOp::Move(first));
    let max = outline.len() - 1;
    for i in 0..=max {
        let a = Point::new(outline[i].0, outline[i].1);
        let next = if i == max {
            first
        } else {
            Point::new(outline[i + 1].0, outline[i + 1].1)
        };
        p.push(PathOp::Quad(a, (a + next) / 2.0));
    }
    p.push(PathOp::Line(first));
    p.push(PathOp::Close);
    p
}

fn transform_path(p: &mut Path, center: Point, angle: f64) {
    for op in p.iter_mut() {
        *op = match *op {
            PathOp::Move(a) => PathOp::Move(rotate_point(a, center, angle)),
            PathOp::Line(a) => PathOp::Line(rotate_point(a, center, angle)),
            PathOp::Quad(a, b) => PathOp::Quad(
                rotate_point(a, center, angle),
                rotate_point(b, center, angle),
            ),
            PathOp::Cubic(a, b, c) => PathOp::Cubic(
                rotate_point(a, center, angle),
                rotate_point(b, center, angle),
                rotate_point(c, center, angle),
            ),
            PathOp::Close => PathOp::Close,
        };
    }
}

/// Extents grown point by point (a point is a rectangle `|` would ignore).
#[derive(Default)]
struct Extent {
    any: bool,
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
}

impl Extent {
    fn add(&mut self, p: Point, pad: f64) {
        if !p.x.is_finite() || !p.y.is_finite() {
            return;
        }
        if !self.any {
            self.min_x = p.x;
            self.max_x = p.x;
            self.min_y = p.y;
            self.max_y = p.y;
            self.any = true;
        }
        self.min_x = qmin(self.min_x, p.x - pad);
        self.max_x = qmax(self.max_x, p.x + pad);
        self.min_y = qmin(self.min_y, p.y - pad);
        self.max_y = qmax(self.max_y, p.y + pad);
    }

    fn rect(&self) -> Rect {
        if self.any {
            Rect::from_points(
                Point::new(self.min_x, self.min_y),
                Point::new(self.max_x, self.max_y),
            )
        } else {
            Rect::default()
        }
    }
}

fn add_path_bounds(bounds: &mut Extent, p: &Path, pad: f64) {
    for op in p {
        match *op {
            PathOp::Move(a) | PathOp::Line(a) => bounds.add(a, pad),
            PathOp::Quad(a, b) => {
                bounds.add(a, pad);
                bounds.add(b, pad);
            }
            PathOp::Cubic(a, b, c) => {
                bounds.add(a, pad);
                bounds.add(b, pad);
                bounds.add(c, pad);
            }
            PathOp::Close => {}
        }
    }
}

fn sort_doubles(v: &mut [f64]) {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
}

/// The segments of the line through `origin` in direction `dir` inside the closed polygons.
fn clip_line(origin: Point, dir: Point, polygons: &[Vec<Point>]) -> Vec<Line> {
    let mut ts = Vec::new();
    for poly in polygons {
        for w in poly.windows(2) {
            let (a, b) = (w[0], w[1]);
            let ab = b - a;
            let denom = dir.x * ab.y - dir.y * ab.x;
            if denom.abs() < 1e-12 {
                continue;
            }
            let ao = a - origin;
            let t = (ao.x * ab.y - ao.y * ab.x) / denom;
            let u = (ao.x * dir.y - ao.y * dir.x) / denom;
            if (0.0..1.0).contains(&u) {
                ts.push(t);
            }
        }
    }
    sort_doubles(&mut ts);
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < ts.len() {
        if ts[i + 1] - ts[i] > 1e-9 {
            out.push(Line::new(origin + dir * ts[i], origin + dir * ts[i + 1]));
        }
        i += 2;
    }
    out
}

fn clip_line_ellipse(origin: Point, dir: Point, r: &Rect) -> Vec<Line> {
    let (rx, ry) = (r.w / 2.0, r.h / 2.0);
    if rx <= 0.0 || ry <= 0.0 {
        return Vec::new();
    }
    let c = r.center();
    let (ox, oy) = ((origin.x - c.x) / rx, (origin.y - c.y) / ry);
    let (dx, dy) = (dir.x / rx, dir.y / ry);
    let a = dx * dx + dy * dy;
    let b = 2.0 * (ox * dx + oy * dy);
    let cc = ox * ox + oy * oy - 1.0;
    let disc = b * b - 4.0 * a * cc;
    if a <= 0.0 || disc <= 0.0 {
        return Vec::new();
    }
    let s = disc.sqrt();
    let t1 = (-b - s) / (2.0 * a);
    let t2 = (-b + s) / (2.0 * a);
    vec![Line::new(origin + dir * t1, origin + dir * t2)]
}

/// Hatch lines over a region (its bounding box `r`) at `angle`, `gap` apart — at most `limit`.
fn add_hatch_lines(
    out: &mut Vec<Line>,
    r: &Rect,
    angle: f64,
    mut gap: f64,
    limit: usize,
    clip: &dyn Fn(Point, Point) -> Vec<Line>,
) {
    let dir = Point::new(angle.cos(), angle.sin());
    let normal = Point::new(-dir.y, dir.x);
    let (mut lo, mut hi) = (1e300, -1e300);
    for c in [
        r.top_left(),
        r.top_right(),
        r.bottom_left(),
        r.bottom_right(),
    ] {
        let v = c.dot(normal);
        lo = qmin(lo, v);
        hi = qmax(hi, v);
    }
    if !(hi > lo) || !(hi - lo).is_finite() || !(gap > 0.0) || limit < 1 {
        return;
    }
    if (hi - lo) / gap > limit as f64 {
        gap = (hi - lo) / limit as f64;
    }
    let n = limit.min(((hi - lo) / gap - 0.5).ceil() as usize);
    let start = out.len();
    for k in 0..n {
        let offset = lo + gap / 2.0 + k as f64 * gap;
        if offset >= hi {
            break;
        }
        for line in clip(normal * offset, dir) {
            if out.len() - start >= limit {
                return;
            }
            out.push(line);
        }
    }
}

/// The element's shape, unrotated. `max_hatch`: at most so many hatch lines (0: a hatched fill
/// drawn solid; `None`: none at all — bounds and hit tests).
fn local_shape(e: &Element, max_hatch: Option<usize>) -> ElementShape {
    let mut s = ElementShape::default();
    let filled = !transparent(&e.fill);
    let solid = e.fill_style == FillStyle::Solid || max_hatch == Some(0);
    let hatched = filled && !solid && max_hatch.is_some_and(|m| m > 0);
    let max_hatch = max_hatch.unwrap_or(0);
    let gap = qmax(4.0, 4.0 * e.width);
    let cross = e.fill_style == FillStyle::CrossHatch;
    let per_direction = if cross {
        (max_hatch / 2).max(1)
    } else {
        max_hatch
    };
    s.hatch_width = e.width / 2.0;
    let hatch = |out: &mut Vec<Line>, r: &Rect, clip: &dyn Fn(Point, Point) -> Vec<Line>| {
        add_hatch_lines(out, r, HATCH_ANGLE, gap, per_direction, clip);
        if cross {
            add_hatch_lines(out, r, HATCH_ANGLE + PI / 2.0, gap, per_direction, clip);
        }
    };
    let hatch_polygon = |out: &mut Vec<Line>, corners: &[Point]| {
        let mut closed = corners.to_vec();
        closed.push(corners[0]);
        let polygons = vec![closed];
        hatch(out, &pointsf_rect(corners), &|o, d| {
            clip_line(o, d, &polygons)
        });
    };
    match e.r#type {
        ElementType::Freedraw => {
            s.ink = outline_path_of(&stroke_outline(
                &e.points,
                &outline_options(e.width, e.simulate_pressure, true),
            ));
            if filled && e.points.len() >= 3 {
                s.area = polygon_path(&points_of(e), true);
            }
        }
        ElementType::Rectangle => {
            s.outline = rectangle_path(&e.r#box, corner_radius(e));
            if filled && solid {
                s.area = s.outline.clone();
            }
            if hatched {
                hatch_polygon(&mut s.hatch, &box_corners(&e.r#box));
            }
        }
        ElementType::Ellipse => {
            s.outline = ellipse_path(&e.r#box);
            if filled && solid {
                s.area = s.outline.clone();
            }
            if hatched {
                let b = e.r#box;
                hatch(&mut s.hatch, &b, &|o, d| clip_line_ellipse(o, d, &b));
            }
        }
        ElementType::Diamond => {
            s.outline = diamond_path(e);
            if filled && solid {
                s.area = s.outline.clone();
            }
            if hatched {
                hatch_polygon(&mut s.hatch, &diamond_corners(&e.r#box));
            }
        }
        ElementType::Line | ElementType::Arrow => {
            s.outline = linear_path(e);
            let closed = closed_polygon(e);
            if closed && filled && solid {
                s.area = s.outline.clone();
            }
            if closed && hatched {
                hatch_polygon(&mut s.hatch, &points_of(e));
            }
            if e.points.len() >= 2 {
                let n = e.points.len();
                for (kind, tip, from) in [
                    (
                        e.start_arrowhead,
                        point_of(&e.points[0]),
                        point_of(&e.points[1]),
                    ),
                    (
                        e.end_arrowhead,
                        point_of(&e.points[n - 1]),
                        point_of(&e.points[n - 2]),
                    ),
                ] {
                    let (h, full) = arrowhead(kind, tip, from, e.width);
                    if h.is_empty() {
                        continue;
                    }
                    s.heads.push(h);
                    s.head_filled.push(full);
                }
            }
        }
        ElementType::Text | ElementType::Image => {}
    }
    s
}

/// The bounding box of the element's points (an empty rect at the first point for one point).
pub fn points_rect(points: &[StrokePoint]) -> Rect {
    let mut extent = Extent::default();
    for p in points {
        extent.add(point_of(p), 0.0);
    }
    extent.rect()
}

/// `p` rotated by `angle` radians (clockwise on screen) about `center`.
pub fn rotate_point(p: Point, center: Point, angle: f64) -> Point {
    if angle == 0.0 {
        return p;
    }
    let (c, s) = (angle.cos(), angle.sin());
    let d = p - center;
    center + Point::new(d.x * c - d.y * s, d.x * s + d.y * c)
}

/// The centre the element rotates about.
pub fn element_center(e: &Element) -> Point {
    if has_points(e.r#type) {
        points_rect(&e.points).center()
    } else {
        e.r#box.center()
    }
}

/// The dash pattern of the element's outline in scene units.
pub fn dash_pattern(e: &Element) -> Vec<f64> {
    match e.stroke_style {
        StrokeStyle::Dashed => vec![8.0, 8.0 + e.width],
        StrokeStyle::Dotted => vec![1.5, 6.0 + e.width],
        StrokeStyle::Solid => Vec::new(),
    }
}

/// The radius of a rounded rectangle's corners.
pub fn corner_radius(e: &Element) -> f64 {
    radius_for(qmin(e.r#box.w.abs(), e.r#box.h.abs()), e.roundness)
}

/// The arrowhead `head` at `tip`, the end of a segment from `from`, for a stroke `width` wide
/// (empty when the segment has no length), and whether it is filled.
pub fn arrowhead(head: Arrowhead, tip: Point, from: Point, width: f64) -> (Path, bool) {
    let length = distance(tip, from);
    if head == Arrowhead::None || !(length > 0.0) || !length.is_finite() {
        return (Path::new(), false);
    }
    let dir = (tip - from) / length;
    let diamond = matches!(head, Arrowhead::Diamond | Arrowhead::DiamondOutline);
    let arrow = matches!(head, Arrowhead::Arrow | Arrowhead::Other);
    let size = if arrow {
        25.0
    } else if diamond {
        12.0
    } else {
        15.0
    };
    let min_size = qmin(size, length * if diamond { 0.25 } else { 0.5 });
    let base = tip - dir * min_size;
    if matches!(
        head,
        Arrowhead::Dot | Arrowhead::Circle | Arrowhead::CircleOutline
    ) {
        let r = qmax(0.5, (min_size + width - 2.0) / 2.0);
        return (
            ellipse_path(&Rect::from_size(
                tip - Point::new(r, r),
                Size::new(2.0 * r, 2.0 * r),
            )),
            head != Arrowhead::CircleOutline,
        );
    }
    let degrees = if arrow {
        if min_size < size { 30.0 } else { 20.0 }
    } else if head == Arrowhead::Bar {
        90.0
    } else {
        25.0
    };
    let angle = degrees * PI / 180.0;
    let a = rotate_point(base, tip, -angle);
    let b = rotate_point(base, tip, angle);
    match head {
        Arrowhead::Bar => (polygon_path(&[a, b], false), false),
        Arrowhead::Triangle | Arrowhead::TriangleOutline => (
            polygon_path(&[tip, a, b], true),
            head == Arrowhead::Triangle,
        ),
        Arrowhead::Diamond | Arrowhead::DiamondOutline => {
            let opposite = tip - dir * min_size * 2.0;
            (
                polygon_path(&[tip, a, opposite, b], true),
                head == Arrowhead::Diamond,
            )
        }
        _ => (polygon_path(&[a, tip, b], false), false),
    }
}

/// The bounding box of a text's or a picture's box rotated about its centre.
fn box_bounds(r: &Rect, angle: f64) -> Rect {
    let c = r.center();
    let mut extent = Extent::default();
    for p in [
        r.top_left(),
        r.top_right(),
        r.bottom_right(),
        r.bottom_left(),
    ] {
        extent.add(rotate_point(p, c, angle), 0.0);
    }
    let mut out = extent.rect();
    if out.w <= 0.0 || out.h <= 0.0 {
        out = Rect::from_size(
            out.top_left(),
            Size::new(qmax(out.w, 0.01), qmax(out.h, 0.01)),
        );
    }
    out
}

fn shape_of(e: &Element, rotated: bool, max_hatch: Option<usize>) -> ElementShape {
    let mut s = local_shape(e, max_hatch);
    if rotated && e.angle != 0.0 && e.angle.is_finite() {
        let center = element_center(e);
        transform_path(&mut s.area, center, e.angle);
        transform_path(&mut s.ink, center, e.angle);
        transform_path(&mut s.outline, center, e.angle);
        for h in &mut s.heads {
            transform_path(h, center, e.angle);
        }
        for l in &mut s.hatch {
            *l = Line::new(
                rotate_point(l.p1, center, e.angle),
                rotate_point(l.p2, center, e.angle),
            );
        }
    }
    let mut extent = Extent::default();
    if e.r#type == ElementType::Freedraw {
        add_path_bounds(&mut extent, &s.ink, 0.0);
        add_path_bounds(&mut extent, &s.area, 0.0);
        s.bounds = extent.rect();
        return s;
    }
    if matches!(e.r#type, ElementType::Text | ElementType::Image) {
        s.bounds = box_bounds(&e.r#box, if rotated { e.angle } else { 0.0 });
        return s;
    }
    let pad = qmax(0.0, e.width) / 2.0;
    add_path_bounds(&mut extent, &s.outline, pad);
    for h in &s.heads {
        add_path_bounds(&mut extent, h, pad);
    }
    s.bounds = extent.rect();
    s
}

/// The element's shape (`rotated` false: without its rotation); at most `hatch_lines` hatch
/// lines (up to [`MAX_HATCH_LINES`]; 0: a hatched fill drawn solid).
pub fn element_shape(e: &Element, rotated: bool, hatch_lines: usize) -> ElementShape {
    shape_of(e, rotated, Some(hatch_lines.min(MAX_HATCH_LINES)))
}

/// `element_shape(e, true, MAX_HATCH_LINES).bounds` — for text and pictures without the paths.
pub fn element_bounds(e: &Element) -> Rect {
    if matches!(e.r#type, ElementType::Text | ElementType::Image) {
        return box_bounds(&e.r#box, e.angle);
    }
    shape_of(e, true, None).bounds
}

/// A line of a text element: its text and where it starts on its baseline.
#[derive(Debug, Clone, PartialEq)]
pub struct TextLine {
    pub text: String,
    pub baseline: Point,
}

/// The lines of a text element, unrotated (see the C++ header).
pub fn text_lines(e: &Element) -> Vec<TextLine> {
    let text: String = e.text.chars().filter(|&c| c != '\r').collect();
    let step = e.font_size * e.line_height;
    let x = match e.text_align {
        TextAlign::Center => e.r#box.center().x,
        TextAlign::Right => e.r#box.right(),
        TextAlign::Left => e.r#box.left(),
    };
    text.split('\n')
        .enumerate()
        .map(|(i, line)| TextLine {
            text: line.to_owned(),
            baseline: Point::new(
                x,
                e.r#box.top() + i as f64 * step + 0.5 * step + 0.35 * e.font_size,
            ),
        })
        .collect()
}

/// An SVG path's `d` of a path moved by (dx, dy), numbers with at most two decimals.
pub fn path_to_svg(path: &Path, dx: f64, dy: f64) -> String {
    let pt = |p: Point| {
        format!(
            "{},{}",
            format_number(p.x + dx, 2),
            format_number(p.y + dy, 2)
        )
    };
    let mut d = String::with_capacity(path.len() * 20);
    for op in path {
        if !d.is_empty() {
            d.push(' ');
        }
        match *op {
            PathOp::Move(a) => {
                d.push('M');
                d += &pt(a);
            }
            PathOp::Line(a) => {
                d.push('L');
                d += &pt(a);
            }
            PathOp::Quad(a, b) => {
                d.push('Q');
                d += &pt(a);
                d.push(' ');
                d += &pt(b);
            }
            PathOp::Cubic(a, b, c) => {
                d.push('C');
                d += &pt(a);
                d.push(' ');
                d += &pt(b);
                d.push(' ');
                d += &pt(c);
            }
            PathOp::Close => d.push('Z'),
        }
    }
    d
}

/// The path as polylines (curves flattened to within about `tolerance`); a closed subpath ends
/// with its first point again.
pub fn flatten(path: &Path, tolerance: f64) -> Vec<Vec<Point>> {
    let mut out = Vec::new();
    let mut current: Vec<Point> = Vec::new();
    let (mut start, mut last) = (Point::default(), Point::default());
    let steps = |length: f64| -> i32 {
        x86_i32((qmax(0.0, length) / qmax(0.01, tolerance)).sqrt().ceil()).clamp(1, 64)
    };
    let flush = |out: &mut Vec<Vec<Point>>, current: &mut Vec<Point>| {
        if !current.is_empty() {
            out.push(std::mem::take(current));
        }
    };
    for op in path {
        match *op {
            PathOp::Move(a) => {
                flush(&mut out, &mut current);
                start = a;
                last = a;
                current.push(a);
            }
            PathOp::Line(a) => {
                current.push(a);
                last = a;
            }
            PathOp::Quad(a, b) => {
                let n = steps(distance(last, a) + distance(a, b));
                for i in 1..=n {
                    let t = f64::from(i) / f64::from(n);
                    let u = 1.0 - t;
                    current.push(last * (u * u) + a * (2.0 * u * t) + b * (t * t));
                }
                last = b;
            }
            PathOp::Cubic(a, b, c) => {
                let n = steps(distance(last, a) + distance(a, b) + distance(b, c));
                for i in 1..=n {
                    let t = f64::from(i) / f64::from(n);
                    let u = 1.0 - t;
                    current.push(
                        last * (u * u * u)
                            + a * (3.0 * u * u * t)
                            + b * (3.0 * u * t * t)
                            + c * (t * t * t),
                    );
                }
                last = c;
            }
            PathOp::Close => {
                if current.last().is_some_and(|l| *l != start) {
                    current.push(start);
                }
                last = start;
                flush(&mut out, &mut current);
            }
        }
    }
    flush(&mut out, &mut current);
    out
}

/// The shortest distance between the segments ab and cd (0 when they cross).
pub fn segment_distance(a: Point, b: Point, c: Point, d: Point) -> f64 {
    let cross =
        |o: Point, p: Point, q: Point| (p.x - o.x) * (q.y - o.y) - (p.y - o.y) * (q.x - o.x);
    let (d1, d2, d3, d4) = (
        cross(c, d, a),
        cross(c, d, b),
        cross(a, b, c),
        cross(a, b, d),
    );
    if ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
    {
        return 0.0;
    }
    // (std::min of an initializer list: the first of the least.)
    let mut m = point_segment(a, c, d);
    for v in [
        point_segment(b, c, d),
        point_segment(c, a, b),
        point_segment(d, a, b),
    ] {
        if v < m {
            m = v;
        }
    }
    m
}

/// `p` is inside the polygon (even-odd; the last point joins the first).
pub fn point_in_polygon(p: Point, polygon: &[Point]) -> bool {
    let n = polygon.len();
    if n < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (polygon[i], polygon[j]);
        if (a.y > p.y) != (b.y > p.y) {
            let x = (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x;
            if p.x < x {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

struct HitShape {
    lines: Vec<Vec<Point>>,
    areas: Vec<Vec<Point>>,
}

fn hit_shape(e: &Element) -> HitShape {
    let s = local_shape(e, None);
    let mut lines = flatten(&s.outline, 1.0);
    let areas = if !transparent(&e.fill) && (is_shape(e.r#type) || closed_polygon(e)) {
        lines.clone()
    } else {
        Vec::new()
    };
    for head in &s.heads {
        lines.extend(flatten(head, 1.0));
    }
    HitShape { lines, areas }
}

/// `within(a, b)` holds for a segment of the polyline: each point to the next, the last alone.
fn any_segment(points: &[Point], within: &dyn Fn(Point, Point) -> bool) -> bool {
    let n = points.len();
    (0..n).any(|k| within(points[k], points[(k + 1).min(n - 1)]))
}

/// A tap at `scene` hits the element (see the C++ header). Locked elements are never hit.
pub fn hit_test(e: &Element, scene: Point, tolerance: f64) -> bool {
    if e.locked || !scene.x.is_finite() || !scene.y.is_finite() {
        return false;
    }
    let p = rotate_point(scene, element_center(e), -e.angle);
    match e.r#type {
        ElementType::Freedraw => {
            let reach = tolerance + e.width * 4.25 / 2.0;
            return any_segment(&points_of(e), &|a, b| point_segment(p, a, b) <= reach)
                || (!transparent(&e.fill) && point_in_polygon(p, &points_of(e)));
        }
        ElementType::Text | ElementType::Image => {
            return e
                .r#box
                .adjusted(-tolerance, -tolerance, tolerance, tolerance)
                .contains(p);
        }
        _ => {}
    }
    let h = hit_shape(e);
    let reach = tolerance + e.width / 2.0;
    let within = |a: Point, b: Point| point_segment(p, a, b) <= reach;
    if h.lines.iter().any(|line| any_segment(line, &within)) {
        return true;
    }
    h.areas.iter().any(|area| point_in_polygon(p, area))
}

/// The eraser's move from `a` to `b` (a disc of radius `reach`) touches the element.
pub fn touches_segment(e: &Element, a: Point, b: Point, reach: f64) -> bool {
    if e.locked {
        return false;
    }
    let center = element_center(e);
    let la = rotate_point(a, center, -e.angle);
    let lb = rotate_point(b, center, -e.angle);
    let touches =
        |line: &[Point], r: f64| any_segment(line, &|p, q| segment_distance(la, lb, p, q) <= r);
    match e.r#type {
        ElementType::Freedraw => return touches(&points_of(e), reach + e.width * 4.25 * 0.5),
        ElementType::Text | ElementType::Image => {
            let corners = box_corners(&e.r#box);
            if point_in_polygon(la, &corners) || point_in_polygon(lb, &corners) {
                return true;
            }
            return (0..4)
                .any(|k| segment_distance(la, lb, corners[k], corners[(k + 1) % 4]) <= reach);
        }
        _ => {}
    }
    let h = hit_shape(e);
    let r = reach + e.width / 2.0;
    if h.lines.iter().any(|line| touches(line, r)) {
        return true;
    }
    h.areas
        .iter()
        .any(|area| point_in_polygon(la, area) || point_in_polygon(lb, area))
}

/// The samples [`lasso_selects`] takes of the element.
pub fn lasso_samples(e: &Element) -> Vec<Point> {
    const MAX_SAMPLES: usize = 64;
    let evenly = |all: Vec<Point>| -> Vec<Point> {
        if all.len() <= MAX_SAMPLES {
            return all;
        }
        (0..MAX_SAMPLES)
            .map(|i| all[i * (all.len() - 1) / (MAX_SAMPLES - 1)])
            .collect()
    };
    let mut samples = match e.r#type {
        ElementType::Freedraw => evenly(points_of(e)),
        ElementType::Line | ElementType::Arrow => {
            let pts = points_of(e);
            let mut dense = Vec::new();
            for i in 0..pts.len() {
                dense.push(pts[i]);
                if i + 1 < pts.len() {
                    let len = distance(pts[i], pts[i + 1]);
                    let n = qmin(1000.0, (len / 8.0).floor()) as i32;
                    for k in 1..n {
                        dense.push(pts[i] + (pts[i + 1] - pts[i]) * (f64::from(k) / f64::from(n)));
                    }
                }
            }
            evenly(dense)
        }
        _ => {
            let r = e.r#box;
            let c = r.center();
            vec![
                r.top_left(),
                r.top_right(),
                r.bottom_right(),
                r.bottom_left(),
                Point::new(c.x, r.top()),
                Point::new(r.right(), c.y),
                Point::new(c.x, r.bottom()),
                Point::new(r.left(), c.y),
                c,
            ]
        }
    };
    if e.angle != 0.0 {
        let center = element_center(e);
        for p in &mut samples {
            *p = rotate_point(*p, center, e.angle);
        }
    }
    samples
}

/// The lasso (a closed polygon of three points or more) takes the element: at least half of its
/// samples inside. Locked: never.
pub fn lasso_selects(e: &Element, lasso: &[Point]) -> bool {
    if e.locked || lasso.len() < 3 {
        return false;
    }
    let samples = lasso_samples(e);
    if samples.is_empty() {
        return false;
    }
    let inside = samples
        .iter()
        .filter(|p| point_in_polygon(**p, lasso))
        .count();
    inside * 2 >= samples.len()
}
