//! The pixel arithmetic every renderer shares (`src/atrament/raster/pixelmath.h`), so the GPU
//! renderers' instances land on the very pixels and colours the CPU renderer draws: which whole
//! pixels a rectangle touches, where a sprite's origin falls, radii, border widths and far
//! rectangles clamped, a colour premultiplied, CSS's gradient line. One place for each decision.

use atrament_base::{Color, Corners, Edges, Rect, Size, fmax, fmin};
use atrament_scene::AtlasTile;

/// Whole pixels [x0, x1) × [y0, y1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IRect {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

impl IRect {
    pub const fn new(x0: i32, y0: i32, x1: i32, y1: i32) -> IRect {
        IRect { x0, y0, x1, y1 }
    }
    pub fn is_empty(&self) -> bool {
        self.x0 >= self.x1 || self.y0 >= self.y1
    }
    pub fn area(&self) -> usize {
        if self.is_empty() {
            0
        } else {
            (self.x1 - self.x0) as usize * (self.y1 - self.y0) as usize
        }
    }
    pub fn intersected(&self, o: &IRect) -> IRect {
        IRect::new(
            self.x0.max(o.x0),
            self.y0.max(o.y0),
            self.x1.min(o.x1),
            self.y1.min(o.y1),
        )
    }
}

/// floor of `v` kept within [lo, hi]; NaN gives lo.
#[inline]
pub fn floor_in(v: f32, lo: i32, hi: i32) -> i32 {
    if !(v > lo as f32) {
        return lo;
    }
    if !(v < hi as f32) {
        return hi;
    }
    let i = v as i32;
    if i as f32 > v { i - 1 } else { i }
}

/// ceil of `v` kept within [lo, hi]; NaN gives lo.
#[inline]
pub fn ceil_in(v: f32, lo: i32, hi: i32) -> i32 {
    if !(v > lo as f32) {
        return lo;
    }
    if !(v < hi as f32) {
        return hi;
    }
    let i = v as i32;
    if (i as f32) < v { i + 1 } else { i }
}

/// The whole pixels a rectangle touches (edges rounded outwards), cut to `clip`; nothing for an
/// empty or NaN rectangle.
pub fn pixels_covering(r: &Rect, clip: &IRect) -> IRect {
    if r.is_empty() {
        return IRect::default();
    }
    let p = IRect::new(
        floor_in(r.left(), clip.x0, clip.x1),
        floor_in(r.top(), clip.y0, clip.y1),
        ceil_in(r.right(), clip.x0, clip.x1),
        ceil_in(r.bottom(), clip.y0, clip.y1),
    );
    if p.is_empty() { IRect::default() } else { p }
}

/// The whole pixel a sprite's origin falls on (half-way rounds up), or None for NaN and far away
/// values.
pub fn pixel_origin(v: f32) -> Option<i32> {
    if !(v.abs() < 1e9) {
        return None;
    }
    Some(floor_in(v + 0.5, -1_000_000_000, 1_000_000_000))
}

/// Where a monochrome sprite's texels land: those of its tile that exist in its page at texel +
/// (sx, sy), cut to `clip`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpritePlacement {
    pub region: IRect,
    pub sx: i64,
    pub sy: i64,
}

pub fn sprite_placement(
    tile: &AtlasTile,
    page_width: i32,
    page_height: i32,
    bounds: &Rect,
    clip: &IRect,
) -> Option<SpritePlacement> {
    let origin_x = pixel_origin(bounds.left())?;
    let origin_y = pixel_origin(bounds.top())?;
    let tx0 = (tile.x as i64).max(0);
    let ty0 = (tile.y as i64).max(0);
    let tx1 = (tile.x as i64 + tile.width as i64).min(page_width as i64);
    let ty1 = (tile.y as i64 + tile.height as i64).min(page_height as i64);
    let sx = origin_x as i64 - tile.x as i64;
    let sy = origin_y as i64 - tile.y as i64;
    // (std::clamp's order: never a panic, whatever the clip.)
    let within = |v: i64, lo: i32, hi: i32| {
        if v < lo as i64 {
            lo
        } else if v > hi as i64 {
            hi
        } else {
            v as i32
        }
    };
    let region = IRect::new(
        within(tx0 + sx, clip.x0, clip.x1),
        within(ty0 + sy, clip.y0, clip.y1),
        within(tx1 + sx, clip.x0, clip.x1),
        within(ty1 + sy, clip.y0, clip.y1),
    );
    if region.is_empty() {
        return None;
    }
    Some(SpritePlacement { region, sx, sy })
}

/// A colour sprite's texels that may be read: its tile within its page.
pub fn tile_texels(tile: &AtlasTile, page_width: i32, page_height: i32) -> IRect {
    let x0 = tile.x.clamp(0, page_width.max(0));
    let y0 = tile.y.clamp(0, page_height.max(0));
    IRect::new(
        x0,
        y0,
        (tile.x as i64 + tile.width as i64).clamp(x0 as i64, page_width.max(x0) as i64) as i32,
        (tile.y as i64 + tile.height as i64).clamp(y0 as i64, page_height.max(y0) as i64) as i32,
    )
}

/// [0, 1]; NaN gives 0.
#[inline]
pub fn clamp01(v: f32) -> f32 {
    if v > 0.0 {
        if v < 1.0 { v } else { 1.0 }
    } else {
        0.0
    }
}

/// A colour premultiplied in [0, 1], its components clamped first (NaN: 0).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Premul {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

pub fn premul(c: Color) -> Premul {
    let a = clamp01(c.a);
    Premul {
        r: clamp01(c.r) * a,
        g: clamp01(c.g) * a,
        b: clamp01(c.b) * a,
        a,
    }
}

/// Radii no larger than half the shorter side; NaN and negative radii are 0.
pub fn clamp_radii(c: &Corners, s: Size) -> Corners {
    let limit = fmax(0.0, fmin(s.width, s.height) / 2.0);
    let f = |r: f32| if r > 0.0 { fmin(r, limit) } else { 0.0 };
    Corners::new(
        f(c.top_left),
        f(c.top_right),
        f(c.bottom_right),
        f(c.bottom_left),
    )
}

/// Border widths; NaN and negative widths are 0.
pub fn clamp_widths(e: &Edges) -> Edges {
    let f = |w: f32| if w > 0.0 { w } else { 0.0 };
    Edges::new(f(e.top), f(e.right), f(e.bottom), f(e.left))
}

/// A rectangle far larger than the target loses float precision at its far edges: such sides move
/// to `margin` outside the target, which changes no pixel of it when `margin` exceeds every radius
/// and width that shapes those sides.
pub fn limit_to(r: &Rect, target: &IRect, margin: f32) -> Rect {
    Rect::from_ltrb(
        fmax(r.left(), target.x0 as f32 - margin),
        fmax(r.top(), target.y0 as f32 - margin),
        fmin(r.right(), target.x1 as f32 + margin),
        fmin(r.bottom(), target.y1 as f32 + margin),
    )
}

/// CSS's linear-gradient(angle) over `box` as t = gx·x + gy·y + g0: 0° to the top, 90° to the
/// right; the gradient line runs through the centre, as long as the box's projection onto it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GradientLine {
    pub gx: f32,
    pub gy: f32,
    pub g0: f32,
}

pub fn gradient_line(b: &Rect, angle_degrees: f32) -> GradientLine {
    let mut a = angle_degrees % 360.0;
    if a < 0.0 {
        a += 360.0;
    }
    let (dx, dy) = if a == 0.0 {
        (0.0, -1.0)
    } else if a == 90.0 {
        (1.0, 0.0)
    } else if a == 180.0 {
        (0.0, 1.0)
    } else if a == 270.0 {
        (-1.0, 0.0)
    } else {
        let rad = a as f64 * std::f64::consts::PI / 180.0;
        (rad.sin() as f32, -rad.cos() as f32)
    };
    let length = (b.width() * dx).abs() + (b.height() * dy).abs();
    let gx = dx / length;
    let gy = dy / length;
    let c = b.center();
    GradientLine {
        gx,
        gy,
        g0: 0.5 - (c.x * gx + c.y * gy),
    }
}
