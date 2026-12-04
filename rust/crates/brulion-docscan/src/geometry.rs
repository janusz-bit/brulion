//! The geometry of a photographed page: its four corners ([`Quad`]) and the perspective that maps
//! the page's rectangle onto them ([`Homography`], from four pairs of points). Coordinates are an
//! image's pixels: x to the right, y down, (0, 0) the top left corner of the top left pixel.

use crate::{Point, Size, SizeF, lround};

/// A page's corners in the order top left, top right, bottom right, bottom left (clockwise on the
/// screen).
pub type Quad = [Point; 4];

/// The z of (b − a) × (c − b): > 0 a turn clockwise on the screen (y down).
fn turn(a: Point, b: Point, c: Point) -> f64 {
    let u = b - a;
    let v = c - b;
    u.x * v.y - u.y * v.x
}

/// The 8 × 8 system `a` · x = b (its last column) solved by Gaussian elimination with partial
/// pivoting; `None` when it is singular.
#[allow(clippy::needless_range_loop)] // (two rows of the matrix walked in step)
fn solve(a: &mut [[f64; 9]; 8]) -> Option<[f64; 8]> {
    const N: usize = 8;
    for col in 0..N {
        let mut pivot = col;
        for r in col + 1..N {
            if a[r][col].abs() > a[pivot][col].abs() {
                pivot = r;
            }
        }
        if a[pivot][col].abs() < 1e-12 {
            return None;
        }
        a.swap(col, pivot);
        for r in col + 1..N {
            let f = a[r][col] / a[col][col];
            for c in col..=N {
                a[r][c] -= f * a[col][c];
            }
        }
    }
    let mut x = [0.0; N];
    for r in (0..N).rev() {
        let mut sum = a[r][N];
        for c in r + 1..N {
            sum -= a[r][c] * x[c];
        }
        x[r] = sum / a[r][r];
    }
    Some(x)
}

/// Three of the quad's corners lie on a line (or two are the same).
fn degenerate(q: &Quad) -> bool {
    (0..4).any(|skip| turn(q[(skip + 1) % 4], q[(skip + 2) % 4], q[(skip + 3) % 4]).abs() < 1e-9)
}

/// The four points `points` (any order) as a Quad: clockwise around their centre, the one nearest
/// the image's top left corner (the least x + y) first.
pub fn order_corners(points: &Quad) -> Quad {
    let mut centre = Point::default();
    for &p in points {
        centre = centre + p / 4.0;
    }
    let angle = |p: &Point| (p.y - centre.y).atan2(p.x - centre.x);
    let mut out = *points;
    out.sort_by(|a, b| {
        angle(a)
            .partial_cmp(&angle(b))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let first = (0..4)
        .min_by(|&a, &b| {
            (out[a].x + out[a].y)
                .partial_cmp(&(out[b].x + out[b].y))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .unwrap_or(0);
    out.rotate_left(first);
    out
}

/// The quad is convex and not flat: every turn of its outline goes the same way.
pub fn is_convex(quad: &Quad) -> bool {
    let mut clockwise = 0;
    let mut anticlockwise = 0;
    for i in 0..4 {
        let t = turn(quad[i], quad[(i + 1) % 4], quad[(i + 2) % 4]);
        clockwise += i32::from(t > 1e-9);
        anticlockwise += i32::from(t < -1e-9);
    }
    clockwise == 4 || anticlockwise == 4
}

/// Its area (the shoelace formula), 0 for a flat one.
pub fn area(quad: &Quad) -> f64 {
    let mut sum = 0.0;
    for i in 0..4 {
        let a = quad[i];
        let b = quad[(i + 1) % 4];
        sum += a.x * b.y - b.x * a.y;
    }
    sum.abs() / 2.0
}

/// The rectangle of a width × height image, `inset` (a fraction of each side, 0 … 0.45) inside its
/// edges: where the corners start when no page is found.
pub fn full_quad(size: SizeF, inset: f64) -> Quad {
    let f = inset.clamp(0.0, 0.45);
    let dx = size.width * f;
    let dy = size.height * f;
    [
        Point::new(dx, dy),
        Point::new(size.width - dx, dy),
        Point::new(size.width - dx, size.height - dy),
        Point::new(dx, size.height - dy),
    ]
}

/// The quad with each corner moved into the size × size rectangle.
pub fn clamped(quad: &Quad, size: SizeF) -> Quad {
    quad.map(|p| Point::new(p.x.clamp(0.0, size.width), p.y.clamp(0.0, size.height)))
}

/// The size of the straightened page: its longer top / bottom side wide and its longer left /
/// right side high, scaled down to at most `max_side` on the longer side; at least 1 × 1, empty
/// for a quad that is not convex.
pub fn straightened_size(quad: &Quad, max_side: i32) -> Size {
    if !is_convex(quad) {
        return Size::default();
    }
    let w = (quad[1] - quad[0])
        .length()
        .max((quad[2] - quad[3]).length());
    let h = (quad[3] - quad[0])
        .length()
        .max((quad[2] - quad[1]).length());
    let scale = 1.0f64.min(f64::from(max_side.max(1)) / w.max(h));
    Size::new(lround(w * scale).max(1), lround(h * scale).max(1))
}

/// A plane's perspective: the 3 × 3 matrix (row by row, the last element 1) that maps a point
/// (x, y) to ((m0 x + m1 y + m2) / w, (m3 x + m4 y + m5) / w), w = m6 x + m7 y + m8.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Homography {
    pub m: [f64; 9],
}

impl Default for Homography {
    fn default() -> Self {
        Self {
            m: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
        }
    }
}

impl Homography {
    pub fn map(&self, p: Point) -> Point {
        let m = &self.m;
        let w = m[6] * p.x + m[7] * p.y + m[8];
        Point::new(
            (m[0] * p.x + m[1] * p.y + m[2]) / w,
            (m[3] * p.x + m[4] * p.y + m[5]) / w,
        )
    }

    /// The perspective back; `None` when this one is singular.
    pub fn inverted(&self) -> Option<Homography> {
        // The adjugate over the determinant.
        let a = &self.m;
        let c0 = a[4] * a[8] - a[5] * a[7];
        let c1 = a[5] * a[6] - a[3] * a[8];
        let c2 = a[3] * a[7] - a[4] * a[6];
        let det = a[0] * c0 + a[1] * c1 + a[2] * c2;
        if det.abs() < 1e-15 {
            return None;
        }
        let m = [
            c0,
            a[2] * a[7] - a[1] * a[8],
            a[1] * a[5] - a[2] * a[4],
            c1,
            a[0] * a[8] - a[2] * a[6],
            a[2] * a[3] - a[0] * a[5],
            c2,
            a[1] * a[6] - a[0] * a[7],
            a[0] * a[4] - a[1] * a[3],
        ];
        Some(Homography {
            m: m.map(|v| v / det),
        })
    }
}

/// The perspective that maps each corner of `from` onto the same corner of `to`; `None` when
/// there is none (three corners on a line, a corner twice).
pub fn homography(from: &Quad, to: &Quad) -> Option<Homography> {
    if degenerate(from) || degenerate(to) {
        return None;
    }
    // u = (h0 x + h1 y + h2) / (h6 x + h7 y + 1), v likewise with h3 … h5: two rows a pair.
    let mut a = [[0.0; 9]; 8];
    for i in 0..4 {
        let (x, y) = (from[i].x, from[i].y);
        let (u, v) = (to[i].x, to[i].y);
        a[2 * i] = [x, y, 1.0, 0.0, 0.0, 0.0, -x * u, -y * u, u];
        a[2 * i + 1] = [0.0, 0.0, 0.0, x, y, 1.0, -x * v, -y * v, v];
    }
    let h = solve(&mut a)?;
    Some(Homography {
        m: [h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7], 1.0],
    })
}
