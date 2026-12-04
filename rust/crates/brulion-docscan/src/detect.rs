//! Finding the page on a photo: where a sheet of paper, a receipt or a page of a book lies, as the
//! four corners the scan view starts with (the user moves them where they are wrong). Our own
//! method, no OpenCV:
//!
//! 1. the photo shrunk to [`WORK_SIDE`] pixels on its longer side and blurred;
//! 2. the background's brightness: the median of the photo's edge (a page lies inside the photo);
//! 3. what differs from it (Otsu's threshold of the differences, at least [`MIN_CONTRAST`]) is the
//!    page, its text and lines filled in (whatever the background around it does not reach);
//! 4. the largest such region, touching the photo's edge with at most a quarter of it, its convex
//!    hull and the largest quadrilateral on that hull's corners;
//! 5. each side fitted again to the region's edge (a line through the edge's pixels, least
//!    squares) and the corners where those lines meet.
//!
//! No page (`None`): a photo too small, without contrast against its edge, a region too small
//! (under a tenth of the photo), or one that is no quadrilateral (a plate, a face: the
//! quadrilateral covers less than 85 % of it).

use crate::geometry::{Quad, area, clamped, is_convex, order_corners};
use crate::raster::{Gray, blurred, shrunk};
use crate::{Point, SizeF};

/// The size the photo is looked at in (its longer side, in pixels).
pub const WORK_SIDE: i32 = 320;
/// The least difference of brightness between the page and its background (0 … 255).
pub const MIN_CONTRAST: i32 = 24;
/// The least a photo has on its shorter side to be looked at.
pub const MIN_SIDE: i32 = 16;

/// Pixels the page's region is: 1 inside it, 0 outside, row by row.
type Mask = Vec<u8>;

/// The median brightness of the image's outermost two pixels all round.
fn edge_median(image: &Gray) -> i32 {
    let mut values = Vec::new();
    for y in 0..image.height {
        for x in 0..image.width {
            if x < 2 || y < 2 || x >= image.width - 2 || y >= image.height - 2 {
                values.push(image.at(x, y));
            }
        }
    }
    let middle = values.len() / 2;
    let (_, median, _) = values.select_nth_unstable(middle);
    i32::from(*median)
}

/// Each pixel's difference from `background`, counted into `histogram`.
fn differences(image: &Gray, background: i32, histogram: &mut [i32; 256]) -> Vec<u8> {
    image
        .pixels
        .iter()
        .map(|&c| {
            let d = (i32::from(c) - background).unsigned_abs() as usize;
            histogram[d] += 1;
            d as u8
        })
        .collect()
}

/// Pixel `i` joins the flood when its mask is `value` and it was not seen yet.
fn join(mask: &Mask, value: u8, i: usize, seen: &mut [u8], out: &mut Vec<usize>) {
    if mask[i] == value && seen[i] == 0 {
        seen[i] = 1;
        out.push(i);
    }
}

/// The pixels (indices) reached from `seeds` (4-connected) over pixels whose mask is `value`; each
/// one marked in `seen`.
fn flood(mask: &Mask, value: u8, w: i32, h: i32, seeds: &[usize], seen: &mut [u8]) -> Vec<usize> {
    let mut out = Vec::new();
    for &s in seeds {
        join(mask, value, s, seen, &mut out);
    }
    let mut q = 0;
    while q < out.len() {
        let x = (out[q] % w as usize) as i32;
        let y = (out[q] / w as usize) as i32;
        for (nx, ny) in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
            if nx >= 0 && ny >= 0 && nx < w && ny < h {
                join(mask, value, (ny * w + nx) as usize, seen, &mut out);
            }
        }
        q += 1;
    }
    out
}

/// The indices of a w × h image's outermost pixels.
fn edge_indices(w: i32, h: i32) -> Vec<usize> {
    let mut out = Vec::new();
    for x in 0..w {
        out.push(x as usize);
        out.push(((h - 1) * w + x) as usize);
    }
    for y in 0..h {
        out.push((y * w) as usize);
        out.push((y * w + w - 1) as usize);
    }
    out
}

/// What the background reaches from the image's edge over pixels outside `mask` (4-connected)
/// stays out; everything else — the page with its text and lines — is in.
fn filled(mask: &Mask, w: i32, h: i32) -> Mask {
    let mut reached = vec![0u8; mask.len()];
    flood(mask, 0, w, h, &edge_indices(w, h), &mut reached);
    reached.iter().map(|&r| u8::from(r == 0)).collect()
}

/// The largest region of `mask` (its pixels' indices); empty when there is none.
fn largest_region(mask: &Mask, w: i32, h: i32) -> Vec<usize> {
    let mut seen = vec![0u8; mask.len()];
    let mut best = Vec::new();
    for i in 0..mask.len() {
        if mask[i] == 0 || seen[i] != 0 {
            continue;
        }
        let region = flood(mask, 1, w, h, &[i], &mut seen);
        if region.len() > best.len() {
            best = region;
        }
    }
    best
}

/// The region's pixels with a neighbour outside it (or on the image's edge), and how many lie on
/// the image's edge.
fn edge_pixels(region: &[usize], in_region: &Mask, w: i32, h: i32) -> (Vec<(i32, i32)>, i32) {
    let mut out = Vec::new();
    let mut on_image_edge = 0;
    let wu = w as usize;
    for &i in region {
        let x = (i % wu) as i32;
        let y = (i / wu) as i32;
        let image_edge = x == 0 || y == 0 || x == w - 1 || y == h - 1;
        on_image_edge += i32::from(image_edge);
        let beside_outside = || {
            in_region[i - 1] == 0
                || in_region[i + 1] == 0
                || in_region[i - wu] == 0
                || in_region[i + wu] == 0
        };
        if image_edge || beside_outside() {
            out.push((x, y));
        }
    }
    (out, on_image_edge)
}

fn cross(o: Point, a: Point, b: Point) -> f64 {
    (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x)
}

/// The pixels' outer corners, sorted by x then y, each once.
fn corners_of(pixels: &[(i32, i32)]) -> Vec<Point> {
    let mut points: Vec<Point> = Vec::with_capacity(pixels.len() * 4);
    for &(x, y) in pixels {
        for c in 0..4 {
            points.push(Point::new(f64::from(x + (c & 1)), f64::from(y + (c >> 1))));
        }
    }
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    points.dedup();
    points
}

/// The convex hull of the pixels' outer corners (Andrew's monotone chain), clockwise on the
/// screen.
fn hull_of(pixels: &[(i32, i32)]) -> Vec<Point> {
    let points = corners_of(pixels);
    if points.len() < 3 {
        return points;
    }
    let mut hull = vec![Point::default(); points.len() * 2];
    let mut k = 0;
    for &p in &points {
        while k >= 2 && cross(hull[k - 2], hull[k - 1], p) <= 0.0 {
            k -= 1;
        }
        hull[k] = p;
        k += 1;
    }
    let lower = k + 1;
    for i in (0..points.len() - 1).rev() {
        while k >= lower && cross(hull[k - 2], hull[k - 1], points[i]) <= 0.0 {
            k -= 1;
        }
        hull[k] = points[i];
        k += 1;
    }
    hull.truncate(k - 1);
    hull
}

fn triangle(a: Point, b: Point, c: Point) -> f64 {
    cross(a, b, c).abs() / 2.0
}

/// The largest quadrilateral on the corners of the convex polygon `hull` (at least four): for
/// each first corner and opposite corner the best one on either side, each found by a pointer
/// that only moves on while the opposite corner does (the areas are unimodal on a convex
/// polygon).
fn largest_quad(hull: &[Point]) -> Quad {
    let n = hull.len();
    let at = |i: usize| hull[i % n];
    let mut best = -1.0;
    let mut out = [Point::default(); 4];
    for i in 0..n {
        let mut j = i + 1;
        let mut l = i + 3;
        for k in i + 2..=i + n - 2 {
            while j + 1 < k && triangle(at(i), at(j + 1), at(k)) >= triangle(at(i), at(j), at(k)) {
                j += 1;
            }
            l = l.max(k + 1);
            while l + 1 < i + n
                && triangle(at(k), at(l + 1), at(i)) >= triangle(at(k), at(l), at(i))
            {
                l += 1;
            }
            let a = triangle(at(i), at(j), at(k)) + triangle(at(k), at(l), at(i));
            if a > best {
                best = a;
                out = [at(i), at(j), at(k), at(l)];
            }
        }
    }
    out
}

/// A line through `point` along the unit vector `direction`.
#[derive(Clone, Copy)]
struct Line {
    point: Point,
    direction: Point,
}

/// Where two lines meet; `None` when they are (nearly) parallel.
fn meet(a: &Line, b: &Line) -> Option<Point> {
    let det = a.direction.x * b.direction.y - a.direction.y * b.direction.x;
    if det.abs() < 1e-6 {
        return None;
    }
    let d = b.point - a.point;
    let t = (d.x * b.direction.y - d.y * b.direction.x) / det;
    Some(a.point + a.direction * t)
}

/// The line that best fits `points` (total least squares: through their centre along the main
/// axis of their spread).
fn fitted(points: &[Point]) -> Line {
    let mut c = Point::default();
    for &p in points {
        c = c + p / points.len() as f64;
    }
    let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
    for &p in points {
        let d = p - c;
        sxx += d.x * d.x;
        sxy += d.x * d.y;
        syy += d.y * d.y;
    }
    let angle = (2.0 * sxy).atan2(sxx - syy) / 2.0;
    Line {
        point: c,
        direction: Point::new(angle.cos(), angle.sin()),
    }
}

/// The side from `a` to `b` fitted again to the edge pixels near its middle part (their centres
/// moved half a pixel outwards, away from `centre`); the side as it is with too few of them.
fn side_line(a: Point, b: Point, centre: Point, edge: &[(i32, i32)]) -> Line {
    let along = b - a;
    let len = along.x.hypot(along.y);
    let u = along / len;
    let mut normal = Point::new(-u.y, u.x);
    if normal.dot(a - centre) < 0.0 {
        normal = -normal;
    }
    let mut near = Vec::new();
    for &(x, y) in edge {
        let q = Point::new(f64::from(x), f64::from(y)) + Point::new(0.5, 0.5) - a;
        let t = q.dot(u) / len;
        let d = q.dot(normal).abs();
        if t > 0.1 && t < 0.9 && d < 2.5 {
            near.push(a + q + normal * 0.5);
        }
    }
    if near.len() < 8 {
        return Line {
            point: a,
            direction: u,
        };
    }
    fitted(&near)
}

/// The quad's corners where its sides fitted again meet ([`side_line`]); a corner that moves more
/// than three pixels that way stays where it was.
fn refined(quad: &Quad, edge: &[(i32, i32)]) -> Quad {
    let mut centre = Point::default();
    for &p in quad {
        centre = centre + p / 4.0;
    }
    let sides: [Line; 4] =
        std::array::from_fn(|s| side_line(quad[s], quad[(s + 1) % 4], centre, edge));
    let mut out = *quad;
    for c in 0..4 {
        if let Some(p) = meet(&sides[(c + 3) % 4], &sides[c])
            && (p - quad[c]).length() <= 3.0
        {
            out[c] = p;
        }
    }
    out
}

/// The mask of what differs from the photo's edge ([`filled`]), `None` without contrast.
fn page_mask(work: &Gray) -> Option<Mask> {
    let mut histogram = [0i32; 256];
    let diff = differences(work, edge_median(work), &mut histogram);
    let threshold = otsu_threshold(&histogram).max(MIN_CONTRAST);
    let mask: Mask = diff
        .iter()
        .map(|&d| u8::from(i32::from(d) > threshold))
        .collect();
    if !mask.contains(&1) {
        return None;
    }
    Some(filled(&mask, work.width, work.height))
}

/// The page's quad in the shrunk photo `work`, `None` when there is none.
fn quad_in(work: &Gray) -> Option<Quad> {
    let (w, h) = (work.width, work.height);
    let mask = page_mask(work)?;
    let region = largest_region(&mask, w, h);
    if region.len() < w as usize * h as usize / 10 {
        return None;
    }
    let mut in_region: Mask = vec![0; mask.len()];
    for &i in &region {
        in_region[i] = 1;
    }
    let (edge, on_image_edge) = edge_pixels(&region, &in_region, w, h);
    let hull = hull_of(&edge);
    if on_image_edge > (w + h) / 2 || hull.len() < 4 {
        return None;
    }
    let quad = largest_quad(&hull);
    if !is_convex(&quad) || area(&quad) < 0.85 * region.len() as f64 {
        return None;
    }
    Some(order_corners(&refined(&quad, &edge)))
}

/// Otsu's threshold of a histogram: the value that best splits it into two classes (those above
/// it are the second). 0 for an empty histogram.
pub fn otsu_threshold(histogram: &[i32; 256]) -> i32 {
    let (mut total, mut sum) = (0.0, 0.0);
    for (v, &count) in histogram.iter().enumerate() {
        total += f64::from(count);
        sum += v as f64 * f64::from(count);
    }
    let (mut below, mut sum_below) = (0.0, 0.0);
    let mut best = -1.0;
    let mut threshold = 0;
    for (t, &count) in histogram.iter().enumerate() {
        below += f64::from(count);
        sum_below += t as f64 * f64::from(count);
        let above = total - below;
        if below == 0.0 || above == 0.0 {
            continue;
        }
        let mean_below = sum_below / below;
        let mean_above = (sum - sum_below) / above;
        let between = below * above * (mean_below - mean_above) * (mean_below - mean_above);
        if between > best {
            best = between;
            threshold = t as i32;
        }
    }
    threshold
}

/// The page on `photo`: its corners in the photo's pixels ([`order_corners`]' order), or `None`.
pub fn detect_document(photo: &Gray) -> Option<Quad> {
    if photo.is_null() || photo.width.min(photo.height) < MIN_SIDE {
        return None;
    }
    let work = blurred(&blurred(&shrunk(photo, WORK_SIDE)));
    let quad = quad_in(&work)?;
    let sx = f64::from(photo.width) / f64::from(work.width);
    let sy = f64::from(photo.height) / f64::from(work.height);
    let out = quad.map(|p| Point::new(p.x * sx, p.y * sy));
    Some(clamped(
        &out,
        SizeF::new(f64::from(photo.width), f64::from(photo.height)),
    ))
}
