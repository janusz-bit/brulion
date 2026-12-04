//! Vector paths (`src/atrament/scene/vectorpath.h`, docs/ATRAMENT.md "Vector paths and icons"):
//! lines and curves in a path's own coordinates — a diagram's shapes and arrows, an icon's outlines
//! — flattened into device pixels under a transform, then filled, or stroked: the outline of a line
//! of a width with its caps, joins and dashes, as polygons of one winding. Both become the scene's
//! PathPrimitive, which every renderer already fills: a stroke needs no primitive of its own.
//!
//! A stroke is the union of a rectangle per segment, a join per corner (a round disc, a miter or a
//! bevel wedge on the outer side) and a cap per open end, all of one orientation: filled with the
//! non-zero rule (min(|winding|, 1)) the overlaps add nothing. Dashes cut the flattened line into
//! pieces first (on, off… lengths along it, from `dash_offset`), each stroked with the caps.

use std::f32::consts::PI;

use atrament_base::{Point, Rect, fclamp, fmax, fmin, pt};

use crate::scene::PathBuilder;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LineCap {
    #[default]
    Butt,
    Round,
    Square,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LineJoin {
    #[default]
    Miter,
    Round,
    Bevel,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StrokeStyle {
    pub width: f32,
    pub cap: LineCap,
    pub join: LineJoin,
    /// A miter longer than this × half the width becomes a bevel (SVG's).
    pub miter_limit: f32,
    /// On, off, on, off… lengths along the line; empty (or all 0): solid.
    pub dashes: Vec<f32>,
    /// How far into the pattern the line starts.
    pub dash_offset: f32,
}

impl Default for StrokeStyle {
    fn default() -> Self {
        StrokeStyle {
            width: 1.0,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            miter_limit: 4.0,
            dashes: Vec::new(),
            dash_offset: 0.0,
        }
    }
}

impl StrokeStyle {
    pub fn new(width: f32, cap: LineCap, join: LineJoin) -> Self {
        StrokeStyle {
            width,
            cap,
            join,
            ..Default::default()
        }
    }
}

/// p → p × scale + offset: a uniform scale and a translation (what diagrams and icons need).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathTransform {
    pub scale: f32,
    pub offset: Point,
}

impl Default for PathTransform {
    fn default() -> Self {
        PathTransform {
            scale: 1.0,
            offset: Point::default(),
        }
    }
}

impl PathTransform {
    pub fn apply(&self, p: Point) -> Point {
        pt(
            p.x * self.scale + self.offset.x,
            p.y * self.scale + self.offset.y,
        )
    }
}

/// A contour flattened to lines, and whether it was closed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FlatContour {
    pub points: Vec<Point>,
    pub closed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Move(Point),
    Line(Point),
    Quad(Point, Point),
    Cubic(Point, Point, Point),
    Close(Point),
}

/// A quarter of a circle as a cubic: the control points' distance in radii.
#[allow(clippy::excessive_precision)]
const KAPPA: f32 = 0.5522847498;
/// The most pieces one curve or one dash pattern is cut into (malformed input stays bounded).
const MAX_CURVE_STEPS: i32 = 256;
const MAX_DASH_PIECES: usize = 20000;

fn length(p: Point) -> f32 {
    (p.x * p.x + p.y * p.y).sqrt()
}

fn finite(p: Point) -> bool {
    p.x.is_finite() && p.y.is_finite()
}

fn curve_steps(second_difference: f32, factor: f32, tolerance: f32) -> i32 {
    // Wang's formula: n = sqrt(d (d − 1) / 8 · M / tolerance) for a curve of degree d.
    if !(second_difference > 0.0) || !(tolerance > 0.0) {
        return 1;
    }
    let n = (factor * second_difference / tolerance).sqrt().ceil();
    if n.is_finite() {
        (n as i32).clamp(1, MAX_CURVE_STEPS)
    } else {
        MAX_CURVE_STEPS
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct VectorPath {
    ops: Vec<Op>,
    current: Point,
    start: Point,
    open: bool,
}

impl VectorPath {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn move_to(&mut self, p: Point) {
        self.ops.push(Op::Move(p));
        self.current = p;
        self.start = p;
        self.open = true;
    }

    fn ensure_started(&mut self) {
        if !self.open {
            self.move_to(self.current); // after close(): a new contour from the closed one's start
        }
    }

    pub fn line_to(&mut self, p: Point) {
        self.ensure_started();
        self.ops.push(Op::Line(p));
        self.current = p;
    }

    pub fn quad_to(&mut self, control: Point, p: Point) {
        self.ensure_started();
        self.ops.push(Op::Quad(control, p));
        self.current = p;
    }

    pub fn cubic_to(&mut self, control1: Point, control2: Point, p: Point) {
        self.ensure_started();
        self.ops.push(Op::Cubic(control1, control2, p));
        self.current = p;
    }

    pub fn close(&mut self) {
        if !self.open {
            return;
        }
        self.ops.push(Op::Close(self.start));
        self.current = self.start;
        self.open = false;
    }

    /// SVG's elliptical arc (`A`): from the current point to `p` on an ellipse of radii rx, ry
    /// rotated by `rotation_degrees`, the large or the small one of the two arcs, clockwise
    /// (`sweep`, y down) or not. Radii too small for the two points grow as SVG says; zero radii
    /// make a line.
    pub fn arc_to(
        &mut self,
        rx: f32,
        ry: f32,
        rotation_degrees: f32,
        large_arc: bool,
        sweep: bool,
        p: Point,
    ) {
        self.ensure_started();
        let p0 = self.current;
        if !finite(p) || !rx.is_finite() || !ry.is_finite() || !rotation_degrees.is_finite() {
            return;
        }
        if p0 == p {
            return; // SVG: no arc between equal points
        }
        let mut rx = rx.abs();
        let mut ry = ry.abs();
        if rx == 0.0 || ry == 0.0 {
            self.line_to(p);
            return;
        }
        // SVG 1.1 F.6.5: the endpoints to the centre.
        let phi = rotation_degrees * PI / 180.0;
        let cos_phi = phi.cos();
        let sin_phi = phi.sin();
        let dx = (p0.x - p.x) / 2.0;
        let dy = (p0.y - p.y) / 2.0;
        let x1 = cos_phi * dx + sin_phi * dy;
        let y1 = -sin_phi * dx + cos_phi * dy;
        // Radii too small to join the points grow (F.6.6).
        let lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
        if lambda > 1.0 {
            let s = lambda.sqrt();
            rx *= s;
            ry *= s;
        }
        let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
        let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
        let mut coef = if den > 0.0 {
            fmax(0.0, num / den).sqrt()
        } else {
            0.0
        };
        if large_arc == sweep {
            coef = -coef;
        }
        let cx1 = coef * rx * y1 / ry;
        let cy1 = -coef * ry * x1 / rx;
        let c = pt(
            cos_phi * cx1 - sin_phi * cy1 + (p0.x + p.x) / 2.0,
            sin_phi * cx1 + cos_phi * cy1 + (p0.y + p.y) / 2.0,
        );
        let angle =
            |ux: f32, uy: f32, vx: f32, vy: f32| (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
        let ux = (x1 - cx1) / rx;
        let uy = (y1 - cy1) / ry;
        let vx = (-x1 - cx1) / rx;
        let vy = (-y1 - cy1) / ry;
        let theta = angle(1.0, 0.0, ux, uy);
        let mut delta = angle(ux, uy, vx, vy);
        if !sweep && delta > 0.0 {
            delta -= 2.0 * PI;
        } else if sweep && delta < 0.0 {
            delta += 2.0 * PI;
        }
        if !theta.is_finite() || !delta.is_finite() {
            self.line_to(p);
            return;
        }
        // Pieces of at most a quarter turn, each a cubic.
        let pieces = ((delta.abs() / (PI / 2.0) - 1e-4).ceil() as i32).clamp(1, 4);
        let step = delta / pieces as f32;
        let k = 4.0 / 3.0 * (step / 4.0).tan();
        let on_ellipse = |a: f32| {
            let ex = rx * a.cos();
            let ey = ry * a.sin();
            pt(
                c.x + cos_phi * ex - sin_phi * ey,
                c.y + sin_phi * ex + cos_phi * ey,
            )
        };
        let derivative = |a: f32| {
            let ex = -rx * a.sin();
            let ey = ry * a.cos();
            pt(cos_phi * ex - sin_phi * ey, sin_phi * ex + cos_phi * ey)
        };
        let mut a = theta;
        for i in 0..pieces {
            let b = a + step;
            let from = on_ellipse(a);
            let to = if i + 1 == pieces { p } else { on_ellipse(b) };
            self.cubic_to(
                from + derivative(a) * k,
                on_ellipse(b) - derivative(b) * k,
                to,
            );
            a = b;
        }
    }

    /// A closed rectangle with rounded corners (radii clamped to half its sides).
    pub fn add_rect(&mut self, r: Rect, rx: f32, ry: f32) {
        if !(r.width() > 0.0) || !(r.height() > 0.0) {
            return;
        }
        let rx = fclamp(if rx.is_finite() { rx } else { 0.0 }, 0.0, r.width() / 2.0);
        let ry = fclamp(if ry.is_finite() { ry } else { 0.0 }, 0.0, r.height() / 2.0);
        let (l, t, ri, b) = (r.left(), r.top(), r.right(), r.bottom());
        if rx == 0.0 || ry == 0.0 {
            self.move_to(pt(l, t));
            self.line_to(pt(ri, t));
            self.line_to(pt(ri, b));
            self.line_to(pt(l, b));
            self.close();
            return;
        }
        let kx = rx * KAPPA;
        let ky = ry * KAPPA;
        self.move_to(pt(l + rx, t));
        self.line_to(pt(ri - rx, t));
        self.cubic_to(pt(ri - rx + kx, t), pt(ri, t + ry - ky), pt(ri, t + ry));
        self.line_to(pt(ri, b - ry));
        self.cubic_to(pt(ri, b - ry + ky), pt(ri - rx + kx, b), pt(ri - rx, b));
        self.line_to(pt(l + rx, b));
        self.cubic_to(pt(l + rx - kx, b), pt(l, b - ry + ky), pt(l, b - ry));
        self.line_to(pt(l, t + ry));
        self.cubic_to(pt(l, t + ry - ky), pt(l + rx - kx, t), pt(l + rx, t));
        self.close();
    }

    /// A closed ellipse.
    pub fn add_ellipse(&mut self, center: Point, rx: f32, ry: f32) {
        let rx = rx.abs();
        let ry = ry.abs();
        if !(rx > 0.0) || !(ry > 0.0) || !finite(center) {
            return;
        }
        let kx = rx * KAPPA;
        let ky = ry * KAPPA;
        let (x, y) = (center.x, center.y);
        self.move_to(pt(x + rx, y));
        self.cubic_to(pt(x + rx, y + ky), pt(x + kx, y + ry), pt(x, y + ry));
        self.cubic_to(pt(x - kx, y + ry), pt(x - rx, y + ky), pt(x - rx, y));
        self.cubic_to(pt(x - rx, y - ky), pt(x - kx, y - ry), pt(x, y - ry));
        self.cubic_to(pt(x + kx, y - ry), pt(x + rx, y - ky), pt(x + rx, y));
        self.close();
    }

    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }
    /// The last point (the start of the next segment); the origin of an empty path.
    pub fn current_point(&self) -> Point {
        self.current
    }

    /// The points and control points (a curve's bounds are inside).
    pub fn bounds(&self) -> Rect {
        let mut points = self.ops.iter().flat_map(|op| match *op {
            Op::Move(p) | Op::Line(p) | Op::Close(p) => [Some(p), None, None],
            Op::Quad(c, p) => [Some(p), Some(c), None],
            Op::Cubic(c1, c2, p) => [Some(p), Some(c1), Some(c2)],
        });
        let Some(Some(first)) = points.next() else {
            return Rect::default();
        };
        let (mut l, mut t, mut r, mut b) = (first.x, first.y, first.x, first.y);
        for p in points.flatten() {
            l = fmin(l, p.x);
            t = fmin(t, p.y);
            r = fmax(r, p.x);
            b = fmax(b, p.y);
        }
        Rect::from_ltrb(l, t, r, b)
    }

    /// The contours under `t`, curves cut into lines no farther than `tolerance` from them (in the
    /// transformed units: device px).
    pub fn flatten(&self, t: &PathTransform, tolerance: f32) -> Vec<FlatContour> {
        let mut out = Vec::new();
        let mut current = FlatContour::default();
        let mut last = Point::default();
        fn finish(out: &mut Vec<FlatContour>, current: &mut FlatContour) {
            let c = std::mem::take(current);
            if !c.points.is_empty() {
                out.push(c);
            }
        }
        fn add(current: &mut FlatContour, last: &mut Point, p: Point) {
            if finite(p) {
                current.points.push(p);
            }
            *last = p;
        }
        for op in &self.ops {
            match *op {
                Op::Move(p) => {
                    finish(&mut out, &mut current);
                    add(&mut current, &mut last, t.apply(p));
                }
                Op::Line(p) => add(&mut current, &mut last, t.apply(p)),
                Op::Quad(c, p) => {
                    let p0 = last;
                    let c = t.apply(c);
                    let p = t.apply(p);
                    let n = curve_steps(length(p0 - c * 2.0 + p), 0.25, tolerance);
                    for i in 1..=n {
                        let s = i as f32 / n as f32;
                        let m = 1.0 - s;
                        let q = if i == n {
                            p
                        } else {
                            p0 * (m * m) + c * (2.0 * m * s) + p * (s * s)
                        };
                        add(&mut current, &mut last, q);
                    }
                }
                Op::Cubic(c1, c2, p) => {
                    let p0 = last;
                    let c1 = t.apply(c1);
                    let c2 = t.apply(c2);
                    let p = t.apply(p);
                    let m2 = fmax(length(p0 - c1 * 2.0 + c2), length(c1 - c2 * 2.0 + p));
                    let n = curve_steps(m2, 0.75, tolerance);
                    for i in 1..=n {
                        let s = i as f32 / n as f32;
                        let m = 1.0 - s;
                        let q = if i == n {
                            p
                        } else {
                            p0 * (m * m * m)
                                + c1 * (3.0 * m * m * s)
                                + c2 * (3.0 * m * s * s)
                                + p * (s * s * s)
                        };
                        add(&mut current, &mut last, q);
                    }
                }
                Op::Close(p) => {
                    current.closed = true;
                    last = t.apply(p);
                    finish(&mut out, &mut current);
                }
            }
        }
        finish(&mut out, &mut current);
        out
    }
}

/// Fills: every contour closed into `out` (non-zero).
pub fn fill_contours(contours: &[FlatContour], out: &mut PathBuilder) {
    for c in contours {
        if c.points.len() < 3 {
            continue;
        }
        out.move_to(c.points[0]);
        for p in &c.points[1..] {
            out.line_to(*p);
        }
        out.close();
    }
}

/// The pieces of `contours` the dash pattern keeps (open contours); solid: the contours themselves.
pub fn dash_contours(contours: &[FlatContour], dashes: &[f32], offset: f32) -> Vec<FlatContour> {
    let mut pattern = Vec::new();
    let mut period = 0.0f32;
    for &d in dashes {
        if !d.is_finite() || d < 0.0 {
            return contours.to_vec(); // SVG: an invalid pattern is solid
        }
        pattern.push(d);
        period += d;
    }
    if pattern.len() % 2 == 1 {
        // An odd list repeats once (SVG).
        pattern.extend_from_within(..);
    }
    period *= if pattern.len() > dashes.len() {
        2.0
    } else {
        1.0
    };
    if pattern.is_empty() || !(period > 0.0) {
        return contours.to_vec();
    }
    // A pattern far too fine for the line's length is solid (bounded work for any input).
    let mut total = 0.0f32;
    for c in contours {
        let n = c.points.len();
        for i in 1..n + usize::from(c.closed) {
            total += length(c.points[i % n] - c.points[i - 1]);
        }
    }
    if total / period * pattern.len() as f32 > MAX_DASH_PIECES as f32 {
        return contours.to_vec();
    }

    let mut out: Vec<FlatContour> = Vec::new();
    for c in contours {
        if c.points.is_empty() {
            continue;
        }
        let mut pts = c.points.clone();
        if c.closed && pts.len() > 1 {
            pts.push(pts[0]);
        }
        // Where the pattern is at the line's start.
        let mut phase = (if offset.is_finite() { offset } else { 0.0 }) % period;
        if phase < 0.0 {
            phase += period;
        }
        let mut index = 0usize;
        for _ in 0..4 * pattern.len() {
            let len = pattern[index];
            if phase < len || (len == 0.0 && phase == 0.0) {
                break;
            }
            phase -= len;
            index = (index + 1) % pattern.len();
        }
        let mut remaining = pattern[index] - phase;
        let mut on = index.is_multiple_of(2);
        let mut piece = FlatContour::default();
        if on {
            piece.points.push(pts[0]);
        }
        for i in 1..pts.len() {
            let mut a = pts[i - 1];
            let b = pts[i];
            let mut segment = length(b - a);
            while segment > remaining {
                let at = a + (b - a) * (remaining / segment);
                piece.points.push(at);
                if on {
                    out.push(std::mem::take(&mut piece));
                }
                segment -= remaining;
                a = at;
                index = (index + 1) % pattern.len();
                remaining = pattern[index];
                on = !on;
                if out.len() > MAX_DASH_PIECES {
                    return out;
                }
            }
            remaining -= segment;
            if on {
                piece.points.push(b);
            }
        }
        if on && !piece.points.is_empty() {
            out.push(piece);
        }
    }
    out
}

/// Polygons of one orientation (positive area, y down: clockwise on screen) into the builder.
struct OutlineWriter<'a> {
    out: &'a mut PathBuilder,
    scratch: Vec<Point>,
}

impl OutlineWriter<'_> {
    fn polygon(out: &mut PathBuilder, pts: &[Point]) {
        if pts.len() < 3 {
            return;
        }
        let mut area = 0.0f32;
        for i in 0..pts.len() {
            let a = pts[i];
            let b = pts[(i + 1) % pts.len()];
            area += a.x * b.y - b.x * a.y;
        }
        if !(area.abs() > 1e-9) {
            return; // nothing to fill
        }
        if area > 0.0 {
            out.move_to(pts[0]);
            for p in &pts[1..] {
                out.line_to(*p);
            }
        } else {
            out.move_to(pts[pts.len() - 1]);
            for p in pts[..pts.len() - 1].iter().rev() {
                out.line_to(*p);
            }
        }
        out.close();
    }

    fn poly(&mut self, pts: &[Point]) {
        Self::polygon(self.out, pts);
    }

    fn disc(&mut self, c: Point, r: f32, tolerance: f32) {
        let x = fmax(-1.0, 1.0 - tolerance / fmax(r, 1e-6));
        let step = 2.0 * x.acos();
        let n = ((2.0 * PI / fmax(step, 1e-3)).ceil() as i32).clamp(8, 128);
        // The polygon as large as the circle (an inscribed one is smaller: dots and round caps
        // would lose ink), half inside it and half outside.
        let k = (2.0 * PI / (n as f32 * (2.0 * PI / n as f32).sin())).sqrt();
        self.scratch.clear();
        for i in 0..n {
            let a = 2.0 * PI * i as f32 / n as f32;
            self.scratch
                .push(pt(c.x + r * k * a.cos(), c.y + r * k * a.sin()));
        }
        Self::polygon(self.out, &self.scratch);
    }
}

fn normalized(d: Point) -> Point {
    let l = length(d);
    if l > 0.0 { d / l } else { pt(1.0, 0.0) }
}

fn stroke_contour(
    contour: &FlatContour,
    style: &StrokeStyle,
    h: f32,
    tolerance: f32,
    w: &mut OutlineWriter,
) {
    // Points without repeats (a zero-length segment has no direction).
    let mut pts: Vec<Point> = Vec::with_capacity(contour.points.len());
    for &p in &contour.points {
        if !finite(p) {
            continue;
        }
        if pts.last().is_none_or(|last| length(p - *last) > 1e-4) {
            pts.push(p);
        }
    }
    let closed = contour.closed;
    if closed && pts.len() > 1 && length(pts[0] - pts[pts.len() - 1]) <= 1e-4 {
        pts.pop();
    }
    if pts.is_empty() {
        return;
    }
    if pts.len() == 1 {
        // A dot: what the caps make of a line of no length (SVG).
        let p = pts[0];
        match style.cap {
            LineCap::Round => w.disc(p, h, tolerance),
            LineCap::Square => w.poly(&[
                pt(p.x - h, p.y - h),
                pt(p.x + h, p.y - h),
                pt(p.x + h, p.y + h),
                pt(p.x - h, p.y + h),
            ]),
            LineCap::Butt => {}
        }
        return;
    }
    let n = pts.len();
    let segments = if closed { n } else { n - 1 };
    let dirs: Vec<Point> = (0..segments)
        .map(|i| normalized(pts[(i + 1) % n] - pts[i]))
        .collect();
    // Segments.
    for i in 0..segments {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        let nrm = pt(-dirs[i].y, dirs[i].x) * h;
        w.poly(&[a + nrm, b + nrm, b - nrm, a - nrm]);
    }
    // Joins: every corner between two segments.
    let flat = if h > tolerance {
        2.0 * fclamp(1.0 - tolerance / h, -1.0, 1.0).acos()
    } else {
        PI
    };
    let join = |w: &mut OutlineWriter, v: Point, din: Point, dout: Point| {
        let cross = din.x * dout.y - din.y * dout.x;
        let dot = din.x * dout.x + din.y * dout.y;
        let turn = cross.abs().atan2(dot); // 0 … π
        if turn < 1e-4 {
            return; // straight on
        }
        let s = if cross > 0.0 { -1.0 } else { 1.0 }; // the outer side
        let p1 = v + pt(-din.y, din.x) * (s * h);
        let p2 = v + pt(-dout.y, dout.x) * (s * h);
        if style.join == LineJoin::Round {
            if turn < flat {
                // A wedge closer to the arc than the tolerance.
                w.poly(&[v, p1, p2]);
            } else {
                w.disc(v, h, tolerance);
            }
            return;
        }
        let half = (turn / 2.0).cos();
        let limit = fmax(
            1.0,
            if style.miter_limit.is_finite() {
                style.miter_limit
            } else {
                4.0
            },
        );
        if style.join == LineJoin::Miter && half > 1e-4 && 1.0 / half <= limit {
            let bisector = normalized(p1 + p2 - v * 2.0);
            let miter = v + bisector * (h / half);
            w.poly(&[v, p1, miter, p2]);
            return;
        }
        w.poly(&[v, p1, p2]);
    };
    if closed {
        for i in 0..n {
            join(w, pts[i], dirs[(i + segments - 1) % segments], dirs[i]);
        }
    } else {
        for i in 1..n - 1 {
            join(w, pts[i], dirs[i - 1], dirs[i]);
        }
        // Caps at both ends.
        let cap = |w: &mut OutlineWriter, p: Point, outward: Point| match style.cap {
            LineCap::Round => w.disc(p, h, tolerance),
            LineCap::Square => {
                let nrm = pt(-outward.y, outward.x) * h;
                let e = outward * h;
                w.poly(&[p + nrm, p + nrm + e, p - nrm + e, p - nrm]);
            }
            LineCap::Butt => {}
        };
        cap(w, pts[0], -dirs[0]);
        cap(w, pts[n - 1], dirs[dirs.len() - 1]);
    }
}

/// The outline of the stroke of `contours` (lengths in the contours' units) into `out`: contours
/// of one winding, filled non-zero. `tolerance`: how round discs and caps are.
pub fn stroke_contours(
    contours: &[FlatContour],
    style: &StrokeStyle,
    out: &mut PathBuilder,
    tolerance: f32,
) {
    let h = style.width / 2.0;
    if !(h > 0.0) || !h.is_finite() {
        return;
    }
    let mut w = OutlineWriter {
        out,
        scratch: Vec::new(),
    };
    let tolerance = if tolerance > 0.0 { tolerance } else { 0.2 };
    if !style.dashes.is_empty() {
        let pieces = dash_contours(contours, &style.dashes, style.dash_offset);
        for c in &pieces {
            stroke_contour(c, style, h, tolerance, &mut w);
        }
        return;
    }
    for c in contours {
        stroke_contour(c, style, h, tolerance, &mut w);
    }
}
