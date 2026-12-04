//! The outline of a freehand stroke (`drawing/stroke.h`) — a port of perfect-freehand 1.2 (Steve
//! Ruiz, MIT), with the options Excalidraw uses for its `freedraw` elements: size =
//! strokeWidth × 4.25, thinning 0.6, smoothing 0.5, streamline 0.5, the easing sin(t·π/2),
//! pressure simulated from the speed when the device reports none. The same floating-point
//! operations in the same order as the C++, so the SVG paths are the same to the byte.

// (The loops walk positions as perfect-freehand does: indexes on purpose.)
#![allow(clippy::needless_range_loop)]

use crate::number::format_number;

/// A point of a stroke in scene coordinates with the pen's pressure (0–1; 0.5 when the device
/// reports none).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StrokePoint {
    pub x: f64,
    pub y: f64,
    pub pressure: f64,
}

/// A point of an outline.
pub type Point = (f64, f64);

/// The outline's options.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OutlineOptions {
    /// The stroke's base size (Excalidraw: strokeWidth × 4.25).
    pub size: f64,
    pub thinning: f64,
    pub smoothing: f64,
    pub streamline: f64,
    pub simulate_pressure: bool,
    /// The stroke is finished: its last point is taken exactly.
    pub last: bool,
}

impl Default for OutlineOptions {
    fn default() -> Self {
        OutlineOptions {
            size: 8.5,
            thinning: 0.6,
            smoothing: 0.5,
            streamline: 0.5,
            simulate_pressure: true,
            last: true,
        }
    }
}

/// The options Excalidraw draws a stroke of `width` with.
pub fn outline_options(width: f64, simulate_pressure: bool, finished: bool) -> OutlineOptions {
    OutlineOptions {
        size: width * 4.25,
        simulate_pressure,
        last: finished,
        ..OutlineOptions::default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct V(f64, f64);

impl std::ops::Add for V {
    type Output = V;
    fn add(self, o: V) -> V {
        V(self.0 + o.0, self.1 + o.1)
    }
}
impl std::ops::Sub for V {
    type Output = V;
    fn sub(self, o: V) -> V {
        V(self.0 - o.0, self.1 - o.1)
    }
}
impl std::ops::Mul<f64> for V {
    type Output = V;
    fn mul(self, k: f64) -> V {
        V(self.0 * k, self.1 * k)
    }
}
impl std::ops::Neg for V {
    type Output = V;
    fn neg(self) -> V {
        V(-self.0, -self.1)
    }
}

fn per(a: V) -> V {
    V(a.1, -a.0)
}
fn dpr(a: V, b: V) -> f64 {
    a.0 * b.0 + a.1 * b.1
}
fn len(a: V) -> f64 {
    a.0.hypot(a.1)
}
fn dist(a: V, b: V) -> f64 {
    len(a - b)
}
fn dist2(a: V, b: V) -> f64 {
    let d = a - b;
    d.0 * d.0 + d.1 * d.1
}
fn uni(a: V) -> V {
    let l = len(a);
    if l > 0.0 {
        V(a.0 / l, a.1 / l)
    } else {
        V(0.0, 0.0)
    }
}
fn lrp(a: V, b: V, t: f64) -> V {
    a + (b - a) * t
}
fn prj(a: V, b: V, c: f64) -> V {
    a + b * c
}
fn rot_around(a: V, c: V, r: f64) -> V {
    let (s, co) = (r.sin(), r.cos());
    let (px, py) = (a.0 - c.0, a.1 - c.1);
    V(px * co - py * s + c.0, px * s + py * co + c.1)
}

const RATE_OF_PRESSURE_CHANGE: f64 = 0.275;
const FIXED_PI: f64 = std::f64::consts::PI + 0.0001;
const CAP_STEP: f64 = 1.0 / 13.0;
const END_CAP_STEP: f64 = 1.0 / 29.0;

fn easing(t: f64) -> f64 {
    (t * std::f64::consts::PI / 2.0).sin()
}

fn stroke_radius(size: f64, thinning: f64, pressure: f64) -> f64 {
    size * easing(0.5 - thinning * (0.5 - pressure))
}

fn simulated_pressure(prev: f64, distance: f64, size: f64) -> f64 {
    let sp = (distance / size).min(1.0);
    let rp = (1.0 - sp).min(1.0);
    (prev + (rp - prev) * (sp * RATE_OF_PRESSURE_CHANGE)).min(1.0)
}

#[derive(Clone, Copy)]
struct Input {
    point: V,
    /// < 0: none given.
    pressure: f64,
}

#[derive(Clone, Copy)]
struct StrokePt {
    point: V,
    pressure: f64,
    vector: V,
    distance: f64,
    running_length: f64,
}

fn stroke_points(mut pts: Vec<Input>, o: &OutlineOptions) -> Vec<StrokePt> {
    if pts.is_empty() {
        return Vec::new();
    }
    let t = 0.15 + (1.0 - o.streamline) * 0.85;
    if pts.len() == 2 {
        let last = pts.pop().expect("two");
        for i in 1..5 {
            pts.push(Input {
                point: lrp(pts[0].point, last.point, f64::from(i) / 4.0),
                pressure: last.pressure,
            });
        }
    }
    if pts.len() == 1 {
        pts.push(Input {
            point: pts[0].point + V(1.0, 1.0),
            pressure: pts[0].pressure,
        });
    }
    let mut out = Vec::with_capacity(pts.len());
    out.push(StrokePt {
        point: pts[0].point,
        pressure: if pts[0].pressure >= 0.0 {
            pts[0].pressure
        } else {
            0.25
        },
        vector: V(1.0, 1.0),
        distance: 0.0,
        running_length: 0.0,
    });
    let mut reached_minimum_length = false;
    let mut running_length = 0.0;
    let mut prev = out[0];
    let max = pts.len() - 1;
    for i in 1..pts.len() {
        let point = if o.last && i == max {
            pts[i].point
        } else {
            lrp(prev.point, pts[i].point, t)
        };
        if prev.point == point {
            continue;
        }
        let distance = dist(point, prev.point);
        running_length += distance;
        if i < max && !reached_minimum_length {
            if running_length < o.size {
                continue;
            }
            reached_minimum_length = true;
        }
        prev = StrokePt {
            point,
            pressure: if pts[i].pressure >= 0.0 {
                pts[i].pressure
            } else {
                0.5
            },
            vector: uni(prev.point - point),
            distance,
            running_length,
        };
        out.push(prev);
    }
    out[0].vector = if out.len() > 1 {
        out[1].vector
    } else {
        V(0.0, 0.0)
    };
    out
}

fn outline_points(points: &[StrokePt], o: &OutlineOptions) -> Vec<V> {
    if points.is_empty() || o.size <= 0.0 {
        return Vec::new();
    }
    let size = o.size;
    let total_length = points[points.len() - 1].running_length;
    let min_distance = (size * o.smoothing).powi(2);
    let mut left: Vec<V> = Vec::new();
    let mut right: Vec<V> = Vec::new();
    let mut prev_pressure = points[0].pressure;
    for p in points.iter().take(10) {
        let pressure = if o.simulate_pressure {
            simulated_pressure(prev_pressure, p.distance, size)
        } else {
            p.pressure
        };
        prev_pressure = (prev_pressure + pressure) / 2.0;
    }
    let mut radius = stroke_radius(size, o.thinning, points[points.len() - 1].pressure);
    let mut first_radius = -1.0;
    let mut prev_vector = points[0].vector;
    let mut pl = points[0].point;
    let mut pr = pl;
    let mut tl = pl;
    let mut tr = pr;
    let mut prev_point_sharp_corner = false;
    let last = points.len() - 1;
    for i in 0..=last {
        let StrokePt {
            point,
            pressure: point_pressure,
            vector,
            distance,
            running_length,
        } = points[i];
        if i < last && total_length - running_length < 3.0 {
            continue;
        }
        let mut pressure = point_pressure;
        if o.thinning != 0.0 {
            if o.simulate_pressure {
                pressure = simulated_pressure(prev_pressure, distance, size);
            }
            radius = stroke_radius(size, o.thinning, pressure);
        } else {
            radius = size / 2.0;
        }
        if first_radius < 0.0 {
            first_radius = radius;
        }
        radius = radius.max(0.01);
        let next_vector = points[if i < last { i + 1 } else { i }].vector;
        let next_dpr = if i < last {
            dpr(vector, next_vector)
        } else {
            1.0
        };
        let prev_dpr = dpr(vector, prev_vector);
        let point_sharp_corner = prev_dpr < 0.0 && !prev_point_sharp_corner;
        let next_point_sharp_corner = next_dpr < 0.0;
        if point_sharp_corner || next_point_sharp_corner {
            let offset = per(prev_vector) * radius;
            let mut t = 0.0;
            while t <= 1.0 {
                tl = rot_around(point - offset, point, FIXED_PI * t);
                left.push(tl);
                tr = rot_around(point + offset, point, FIXED_PI * -t);
                right.push(tr);
                t += CAP_STEP;
            }
            pl = tl;
            pr = tr;
            if next_point_sharp_corner {
                prev_point_sharp_corner = true;
            }
            continue;
        }
        prev_point_sharp_corner = false;
        if i == last {
            let offset = per(vector) * radius;
            left.push(point - offset);
            right.push(point + offset);
            continue;
        }
        let offset = per(lrp(next_vector, vector, next_dpr)) * radius;
        tl = point - offset;
        if i <= 1 || dist2(pl, tl) > min_distance {
            left.push(tl);
            pl = tl;
        }
        tr = point + offset;
        if i <= 1 || dist2(pr, tr) > min_distance {
            right.push(tr);
            pr = tr;
        }
        prev_pressure = pressure;
        prev_vector = vector;
    }
    let first_point = points[0].point;
    let last_point = if points.len() > 1 {
        points[last].point
    } else {
        first_point + V(1.0, 1.0)
    };
    if points.len() == 1 {
        let start = prj(
            first_point,
            uni(per(first_point - last_point)),
            -(if first_radius >= 0.0 {
                first_radius
            } else {
                radius
            }),
        );
        let mut dot = Vec::new();
        let mut t = CAP_STEP;
        while t <= 1.0 {
            dot.push(rot_around(start, first_point, FIXED_PI * 2.0 * t));
            t += CAP_STEP;
        }
        return dot;
    }
    if left.is_empty() || right.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(left.len() + right.len() + 42);
    out.extend_from_slice(&left);
    let end_cap_start = prj(last_point, per(-points[last].vector), radius);
    let mut t = END_CAP_STEP;
    while t < 1.0 {
        out.push(rot_around(end_cap_start, last_point, FIXED_PI * 3.0 * t));
        t += END_CAP_STEP;
    }
    out.extend(right.iter().rev());
    let mut t = CAP_STEP;
    while t <= 1.0 {
        out.push(rot_around(right[0], first_point, FIXED_PI * t));
        t += CAP_STEP;
    }
    out
}

/// The outline polygon of a stroke (empty for no points); one point gives a dot. Points with
/// coordinates that are not finite are left out.
pub fn stroke_outline(points: &[StrokePoint], options: &OutlineOptions) -> Vec<Point> {
    if !options.size.is_finite() {
        return Vec::new();
    }
    let input: Vec<Input> = points
        .iter()
        .filter(|p| p.x.is_finite() && p.y.is_finite())
        .map(|p| Input {
            point: V(p.x, p.y),
            pressure: if options.simulate_pressure || !p.pressure.is_finite() {
                -1.0
            } else {
                p.pressure.clamp(0.0, 1.0)
            },
        })
        .collect();
    outline_points(&stroke_points(input, options), options)
        .into_iter()
        .map(|v| (v.0, v.1))
        .collect()
}

/// An SVG path of the outline as Excalidraw writes it (perfect-freehand's getSvgPathFromStroke:
/// quadratic curves through the midpoints, closed), coordinates with at most two decimals, moved
/// by (dx, dy). "" for no points.
pub fn outline_to_svg_path(outline: &[Point], dx: f64, dy: f64) -> String {
    if outline.is_empty() {
        return String::new();
    }
    let pt = |p: Point| {
        format!(
            "{},{}",
            format_number(p.0 + dx, 2),
            format_number(p.1 + dy, 2)
        )
    };
    let mid = |a: Point, b: Point| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    let mut d = String::with_capacity(outline.len() * 28 + 16);
    d += "M";
    d += &pt(outline[0]);
    d += " Q";
    for (i, &p) in outline.iter().enumerate() {
        let next = if i + 1 == outline.len() {
            outline[0]
        } else {
            outline[i + 1]
        };
        d.push(' ');
        d += &pt(p);
        d.push(' ');
        d += &pt(mid(p, next));
    }
    d += " L";
    d += &pt(outline[0]);
    d += " Z";
    d
}
