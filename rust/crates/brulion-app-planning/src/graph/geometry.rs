//! Pure geometry of the graph's scene-graph renderer and the label placement shared with the
//! `QPainter` path (`graphgeometry.h`): no scene graph here, so all of it is unit-tested.
//!
//! * Meshes are triangle lists of coloured vertices (`QSGGeometry::ColoredPoint2D`, premultiplied
//!   colours) with 16-bit indices — they work on every RHI backend (GLES2 included) — split into
//!   chunks of at most 65 535 vertices ([`MeshChunks`]).
//! * Antialiasing without shaders: every shape gets a fringe of about one device pixel whose outer
//!   vertices are transparent (`fringe` in the shape's units: 1 / (device pixel ratio · zoom) for
//!   world-space shapes). Shapes thinner than the fringe fade instead of shrinking (their coverage
//!   stays right).
//! * Non-finite coordinates (which should never happen) add nothing: no NaN vertex reaches the GPU.
//!
//! A colour is a `QRgb` (`0xAARRGGBB`); [`premultiplied`] makes a mesh colour of a colour with
//! channels 0 … 1 (`brulion_util::colors::Rgba`).

use std::collections::HashMap;
use std::sync::OnceLock;

use brulion_qt::geom::{Point, Rect, Size};
use brulion_util::colors::Rgba;

/// A packed `QRgb`: `0xAARRGGBB`.
pub type Rgb = u32;

const LABEL_CELL: f64 = 64.0;
const CORNER_SEGMENTS: usize = 4;
const MAX_SEGMENTS: usize = 64;

pub fn rgba(r: u32, g: u32, b: u32, a: u32) -> Rgb {
    (a << 24) | (r << 16) | (g << 8) | b
}

pub fn red(c: Rgb) -> u32 {
    (c >> 16) & 0xff
}

pub fn green(c: Rgb) -> u32 {
    (c >> 8) & 0xff
}

pub fn blue(c: Rgb) -> u32 {
    c & 0xff
}

pub fn alpha(c: Rgb) -> u32 {
    c >> 24
}

/// `qPremultiply`.
fn premultiply(x: Rgb) -> Rgb {
    let a = alpha(x);
    let mut t = (x & 0x00ff_00ff).wrapping_mul(a);
    t = (t + ((t >> 8) & 0x00ff_00ff) + 0x0080_0080) >> 8;
    t &= 0x00ff_00ff;
    let mut g = ((x >> 8) & 0xff).wrapping_mul(a);
    g = (g + ((g >> 8) & 0xff) + 0x80) & 0xff00;
    g | t | (a << 24)
}

/// A mesh vertex: layout of `QSGGeometry::ColoredPoint2D` (premultiplied colour).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    pub x: f32,
    pub y: f32,
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u16>,
}

/// Meshes of at most [`MeshChunks::MAX_VERTICES`] vertices each, in drawing order; `clear()` keeps
/// the allocations (a moving graph rebuilds its meshes on every frame).
#[derive(Debug, Clone, Default)]
pub struct MeshChunks {
    chunks: Vec<Mesh>,
    used: usize,
}

impl MeshChunks {
    pub const MAX_VERTICES: usize = 65535;

    pub fn new() -> Self {
        MeshChunks::default()
    }

    /// The chunk to append `vertices` more vertices to (a new one when the current would
    /// overflow).
    pub fn room(&mut self, vertices: usize) -> &mut Mesh {
        if self.used == 0
            || self.chunks[self.used - 1].vertices.len() + vertices > Self::MAX_VERTICES
        {
            if self.used == self.chunks.len() {
                self.chunks.push(Mesh::default());
            }
            let m = &mut self.chunks[self.used];
            self.used += 1;
            m.vertices.clear();
            m.indices.clear();
            return m;
        }
        &mut self.chunks[self.used - 1]
    }

    pub fn chunks(&self) -> &[Mesh] {
        &self.chunks[..self.used]
    }

    pub fn vertex_count(&self) -> usize {
        self.chunks().iter().map(|m| m.vertices.len()).sum()
    }

    pub fn index_count(&self) -> usize {
        self.chunks().iter().map(|m| m.indices.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.used == 0
    }

    /// Keeps the chunks: `room()` clears each one it uses again.
    pub fn clear(&mut self) {
        self.used = 0;
    }
}

fn finite(p: Point) -> bool {
    p.x.is_finite() && p.y.is_finite()
}

/// The premultiplied colour with its coverage scaled by `factor` (0–1).
fn scaled(c: Rgb, factor: f64) -> Rgb {
    if factor >= 1.0 {
        return c;
    }
    let s = |v: u32| (f64::from(v) * factor.max(0.0)).round() as u32;
    rgba(s(red(c)), s(green(c)), s(blue(c)), s(alpha(c)))
}

/// Offsets across a band of `width` with a fringe, 0 (transparent) | 1 | 2 | 3 (transparent), and
/// their colours (a band thinner than the fringe fades).
struct Band {
    o: [f64; 4],
    colour: [Rgb; 4],
}

fn band(width: f64, fringe: f64, colour: Rgb) -> Band {
    let half = width / 2.0;
    if width >= fringe {
        return Band {
            o: [
                -half - fringe / 2.0,
                -half + fringe / 2.0,
                half - fringe / 2.0,
                half + fringe / 2.0,
            ],
            colour: [0, colour, colour, 0],
        };
    }
    let outer = (width + fringe) / 2.0;
    let faded = scaled(colour, 2.0 * width / (width + fringe));
    Band {
        o: [-outer, 0.0, 0.0, outer],
        colour: [0, faded, faded, 0],
    }
}

fn quad(m: &mut Mesh, a: u16, b: u16, c: u16, d: u16) {
    m.indices.extend_from_slice(&[a, b, c, a, c, d]);
}

/// The triangles of a filled outline of `n` points: for each point a triangle of the fan from the
/// centre vertex `base` over the inner ring (base + 1 …) and a quad of the fringe out to the
/// transparent outer ring (base + 1 + n …).
fn fan_with_fringe(m: &mut Mesh, base: u16, n: u16) {
    for k in 0..n {
        let k1 = (k + 1) % n;
        m.indices
            .extend_from_slice(&[base, base + 1 + k, base + 1 + k1]);
        quad(
            m,
            base + 1 + k,
            base + 1 + n + k,
            base + 1 + n + k1,
            base + 1 + k1,
        );
    }
}

/// cos / sin of the k-th of `segments` equal steps around the circle (tables built once).
fn unit_circle(segments: usize) -> &'static [(f64, f64)] {
    static TABLES: OnceLock<Vec<Vec<(f64, f64)>>> = OnceLock::new();
    let tables = TABLES.get_or_init(|| {
        let mut t: Vec<Vec<(f64, f64)>> = vec![Vec::new(); MAX_SEGMENTS + 1];
        for (n, table) in t.iter_mut().enumerate().skip(3) {
            for k in 0..n {
                let a = 2.0 * std::f64::consts::PI * k as f64 / n as f64;
                table.push((a.cos(), a.sin()));
            }
        }
        t
    });
    &tables[segments.clamp(3, MAX_SEGMENTS)]
}

/// The premultiplied mesh colour of `c` (its alpha times `alpha_factor`).
pub fn premultiplied(c: &Rgba, alpha_factor: f64) -> Rgb {
    let q = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    let a = (c.a * alpha_factor).clamp(0.0, 1.0);
    premultiply(rgba(q(c.r), q(c.g), q(c.b), (a * 255.0).round() as u32))
}

pub fn vertex(p: Point, premultiplied_colour: Rgb) -> Vertex {
    Vertex {
        x: p.x as f32,
        y: p.y as f32,
        r: red(premultiplied_colour) as u8,
        g: green(premultiplied_colour) as u8,
        b: blue(premultiplied_colour) as u8,
        a: alpha(premultiplied_colour) as u8,
    }
}

/// Segments of a disc of `screen_radius` px: clamp(ceil(2π·r / 3 px), 8, 64).
pub fn disc_segments(screen_radius: f64) -> usize {
    if !screen_radius.is_finite() || screen_radius <= 0.0 {
        return 8;
    }
    // Clamped as a double: a huge radius must not overflow the conversion.
    (2.0 * std::f64::consts::PI * screen_radius / 3.0)
        .ceil()
        .clamp(8.0, MAX_SEGMENTS as f64) as usize
}

/// Filled disc with a fringe (centre, an inner ring and a transparent outer ring:
/// 1 + 2·segments vertices).
pub fn append_disc(
    out: &mut MeshChunks,
    centre: Point,
    radius: f64,
    colour: Rgb,
    fringe: f64,
    segments: usize,
) {
    if !finite(centre) || !radius.is_finite() || !fringe.is_finite() || radius <= 0.0 {
        return;
    }
    let segments = segments.clamp(3, MAX_SEGMENTS);
    let inner = (radius - fringe / 2.0).max(0.0);
    let outer = radius + fringe / 2.0;
    let fill = scaled(
        colour,
        if fringe > 0.0 && 2.0 * radius < fringe {
            2.0 * radius / fringe
        } else {
            1.0
        },
    );
    let circle = unit_circle(segments);
    let m = out.room(1 + 2 * segments);
    let base = m.vertices.len() as u16;
    m.vertices.push(vertex(centre, fill));
    for &(cx, cy) in circle {
        m.vertices
            .push(vertex(centre + Point::new(cx, cy) * inner, fill));
    }
    for &(cx, cy) in circle {
        m.vertices
            .push(vertex(centre + Point::new(cx, cy) * outer, 0));
    }
    fan_with_fringe(m, base, segments as u16);
}

/// A circle line of `width` centred on `radius`, with a fringe on both sides.
pub fn append_ring(
    out: &mut MeshChunks,
    centre: Point,
    radius: f64,
    width: f64,
    colour: Rgb,
    fringe: f64,
    segments: usize,
) {
    if !finite(centre)
        || !radius.is_finite()
        || !width.is_finite()
        || !fringe.is_finite()
        || radius <= 0.0
        || width <= 0.0
    {
        return;
    }
    let segments = segments.clamp(3, MAX_SEGMENTS);
    let b = band(width, fringe, colour);
    let circle = unit_circle(segments);
    let m = out.room(4 * segments);
    let base = m.vertices.len() as u16;
    for row in 0..4 {
        let r = (radius + b.o[row]).max(0.0);
        for &(cx, cy) in circle {
            m.vertices
                .push(vertex(centre + Point::new(cx, cy) * r, b.colour[row]));
        }
    }
    let n = segments as u16;
    for row in 0..3u16 {
        for k in 0..n {
            let k1 = (k + 1) % n;
            quad(
                m,
                base + row * n + k,
                base + (row + 1) * n + k,
                base + (row + 1) * n + k1,
                base + row * n + k1,
            );
        }
    }
}

/// A line segment as a quad with fringe quads along both long sides (no caps; 8 vertices, 6
/// triangles); zero length adds nothing.
pub fn append_segment(
    out: &mut MeshChunks,
    a: Point,
    b: Point,
    width: f64,
    colour: Rgb,
    fringe: f64,
) {
    if !finite(a) || !finite(b) || !width.is_finite() || !fringe.is_finite() || width <= 0.0 {
        return;
    }
    let d = b - a;
    let length = d.x.hypot(d.y);
    if length.is_nan() || length <= 0.0 || !length.is_finite() {
        return;
    }
    let normal = Point::new(-d.y / length, d.x / length);
    let across = band(width, fringe, colour);
    let m = out.room(8);
    let base = m.vertices.len() as u16;
    for row in 0..4 {
        m.vertices
            .push(vertex(a + normal * across.o[row], across.colour[row]));
        m.vertices
            .push(vertex(b + normal * across.o[row], across.colour[row]));
    }
    for row in 0..3u16 {
        quad(
            m,
            base + 2 * row,
            base + 2 * row + 1,
            base + 2 * row + 3,
            base + 2 * row + 2,
        );
    }
}

/// A thin line as one quad of width + fringe whose colour carries the coverage (× width / (width +
/// fringe)): 4 vertices and 2 triangles instead of 8 and 6 — for the thousands of edges of a graph;
/// softer sides, the same ink.
pub fn append_line(out: &mut MeshChunks, a: Point, b: Point, width: f64, colour: Rgb, fringe: f64) {
    if !finite(a)
        || !finite(b)
        || !width.is_finite()
        || !fringe.is_finite()
        || width <= 0.0
        || fringe < 0.0
    {
        return;
    }
    let d = b - a;
    let length = d.x.hypot(d.y);
    if length.is_nan() || length <= 0.0 || !length.is_finite() {
        return;
    }
    let half = (width + fringe) / 2.0;
    let n = Point::new(-d.y / length * half, d.x / length * half);
    let c = scaled(colour, width / (width + fringe));
    let m = out.room(4);
    let base = m.vertices.len() as u16;
    m.vertices.push(vertex(a - n, c));
    m.vertices.push(vertex(b - n, c));
    m.vertices.push(vertex(b + n, c));
    m.vertices.push(vertex(a + n, c));
    quad(m, base, base + 1, base + 2, base + 3);
}

pub fn append_rounded_rect(
    out: &mut MeshChunks,
    rect: &Rect,
    radius: f64,
    colour: Rgb,
    fringe: f64,
) {
    if !finite(rect.top_left())
        || !finite(rect.bottom_right())
        || !radius.is_finite()
        || !fringe.is_finite()
        || rect.width() <= 0.0
        || rect.height() <= 0.0
    {
        return;
    }
    let rr = radius.max(0.0).min(rect.width().min(rect.height()) / 2.0);
    // Corners clockwise on screen (y down): top-left, top-right, bottom-right, bottom-left.
    let centres = [
        Point::new(rect.left() + rr, rect.top() + rr),
        Point::new(rect.right() - rr, rect.top() + rr),
        Point::new(rect.right() - rr, rect.bottom() - rr),
        Point::new(rect.left() + rr, rect.bottom() - rr),
    ];
    let pi = std::f64::consts::PI;
    let starts = [pi, 1.5 * pi, 0.0, 0.5 * pi];
    const POINTS: usize = 4 * (CORNER_SEGMENTS + 1);
    let m = out.room(1 + 2 * POINTS);
    let base = m.vertices.len() as u16;
    m.vertices.push(vertex(rect.center(), colour));
    let mut outline = [Point::default(); POINTS];
    let mut normals = [Point::default(); POINTS];
    let mut i = 0;
    for c in 0..4 {
        for k in 0..=CORNER_SEGMENTS {
            let a = starts[c] + 0.5 * pi * k as f64 / CORNER_SEGMENTS as f64;
            normals[i] = Point::new(a.cos(), a.sin());
            outline[i] = centres[c] + normals[i] * rr;
            i += 1;
        }
    }
    for i in 0..POINTS {
        m.vertices
            .push(vertex(outline[i] - normals[i] * (fringe / 2.0), colour));
    }
    for i in 0..POINTS {
        m.vertices
            .push(vertex(outline[i] + normals[i] * (fringe / 2.0), 0));
    }
    fan_with_fringe(m, base, POINTS as u16);
}

/// A node that wants a label (screen coordinates), in priority order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LabelCandidate {
    pub node: i32,
    pub centre: Point,
    /// The disc's radius on screen.
    pub radius: f64,
    /// The label text's size.
    pub text: Size,
    /// The highlighted node: placed below it even over other labels.
    pub always: bool,
}

fn cell_key(cx: i32, cy: i32) -> u64 {
    (u64::from(cx as u32) << 32) | u64::from(cy as u32)
}

/// Calls `f` for each grid cell `rect` covers until it says true; true when it did.
fn cells(rect: &Rect, f: &mut dyn FnMut(i32, i32) -> bool) -> bool {
    let c0 = (rect.left() / LABEL_CELL).floor() as i32;
    let c1 = (rect.right() / LABEL_CELL).floor() as i32;
    let r0 = (rect.top() / LABEL_CELL).floor() as i32;
    let r1 = (rect.bottom() / LABEL_CELL).floor() as i32;
    for cx in c0..=c1 {
        for cy in r0..=r1 {
            if f(cx, cy) {
                return true;
            }
        }
    }
    false
}

/// `GraphItem`'s label rule: a box of text + (6, 2) px below the node, else above, right, left —
/// the first that overlaps no label placed before (on a 64-px grid); `always` takes the first. At
/// most `max_labels`. One rect per candidate, in candidate order (a null rect: not placed).
/// `inside` (not empty: the new look's view): each of those places moved inside it first, so no
/// label is cut at the view's edge.
pub fn place_labels(ordered: &[LabelCandidate], max_labels: usize, inside: &Rect) -> Vec<Rect> {
    // (A place moved inside the view, keeping its size: its left and top edges clamped.)
    let within = |r: Rect| -> Rect {
        if inside.is_empty() {
            return r;
        }
        let mut r = r;
        let max_x = inside.left().max(inside.right() - r.w);
        r.x = r.x.max(inside.left()).min(max_x);
        let max_y = inside.top().max(inside.bottom() - r.h);
        r.y = r.y.max(inside.top()).min(max_y);
        r
    };
    let mut out = vec![Rect::default(); ordered.len()];
    let mut grid: HashMap<u64, Vec<Rect>> = HashMap::new();
    let mut placed: Vec<bool> = Vec::new();
    let mut drawn = 0;
    for (k, c) in ordered.iter().enumerate() {
        if drawn >= max_labels {
            break;
        }
        if c.node < 0
            || !finite(c.centre)
            || !c.radius.is_finite()
            || !(c.text.width >= 0.0 && c.text.height >= 0.0)
        {
            continue;
        }
        let node = c.node as usize;
        if placed.get(node).copied().unwrap_or(false) {
            continue;
        }
        let p = c.centre;
        let r = c.radius;
        let lw = c.text.width + 6.0;
        let lh = c.text.height + 2.0;
        // Below the node; if taken, above, right, left.
        let options = [
            within(Rect::new(p.x - lw / 2.0, p.y + r + 2.0, lw, lh)),
            within(Rect::new(p.x - lw / 2.0, p.y - r - 2.0 - lh, lw, lh)),
            within(Rect::new(p.x + r + 3.0, p.y - lh / 2.0, lw, lh)),
            within(Rect::new(p.x - r - 3.0 - lw, p.y - lh / 2.0, lw, lh)),
        ];
        let overlaps = |rect: &Rect| {
            cells(rect, &mut |cx, cy| {
                grid.get(&cell_key(cx, cy))
                    .is_some_and(|list| list.iter().any(|o| o.intersects(rect)))
            })
        };
        let Some(spot) = options.iter().find(|o| c.always || !overlaps(o)).copied() else {
            continue;
        };
        cells(&spot, &mut |cx, cy| {
            grid.entry(cell_key(cx, cy)).or_default().push(spot);
            false
        });
        if node >= placed.len() {
            placed.resize(node + 1, false);
        }
        placed[node] = true;
        out[k] = spot;
        drawn += 1;
    }
    out
}
