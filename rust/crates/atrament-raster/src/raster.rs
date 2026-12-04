//! The CPU renderer (`src/atrament/raster/raster.cpp`, docs/ATRAMENT.md D6): draws a Scene into
//! premultiplied RGBA8 pixels — the reference every GPU renderer is compared with, the renderer of
//! tests, and the fallback where no GPU works. Exact first: a pixel's coverage is the formula a GPU
//! shader evaluates at the pixel's centre (GPUI's signed distance over one pixel, Evan Wallace's
//! blurred rectangle). Fast second, without changing a byte:
//!   * a row of a rounded shape is split, from its geometry, into the pixels near its edges
//!     (evaluated one by one) and the run between them at one coverage (one span);
//!   * a quad's rows without corners are all alike: the first is recorded as spans of finished
//!     paint and replayed; a vertically symmetric quad or shadow replays its lower rows from its
//!     upper ones;
//!   * blending is 8-bit integer arithmetic (each channel × m / 255, rounded exactly);
//!   * whatever a later opaque quad paints over (16×16 tiles) is skipped (Occlusion).
//!
//! The port keeps the C++'s float arithmetic operation for operation (no fused multiply-adds), so
//! the same scene gives the same bytes as the C++ renderer.

use atrament_base::{Color, Corners, CoverageRasterizer, Pixel, PremulColor, Rect, fmax, fmin};
use atrament_scene::{
    Atlas, AtlasKind, Background, BackgroundKind, ColorSprite, MonochromeSprite, PathPrimitive,
    Picture, Primitive, Quad, Scene, Shadow, Underline,
};

use crate::pixelmath::*;
use wide::{f32x8, i16x8, i32x8, u8x16, u16x8};

/// Pixels the renderer draws into without owning them (a window's buffer): `height` rows of
/// `width` pixels, each row `stride` pixels after the one before (stride ≥ width; the padding after
/// a row's pixels is never touched).
#[derive(Debug)]
pub struct RasterView<'a> {
    pub data: &'a mut [Pixel],
    pub width: i32,
    pub height: i32,
    pub stride: usize,
}

impl RasterView<'_> {
    /// Whether it can be drawn into: rows that do not overlap, all of them inside `data`.
    pub fn is_valid(&self) -> bool {
        self.width >= 0
            && self.height >= 0
            && self.stride >= self.width as usize
            && (self.height == 0
                || self.data.len()
                    >= (self.height as usize - 1) * self.stride + self.width as usize)
    }
    #[inline]
    fn row(&mut self, y: i32) -> &mut [Pixel] {
        let start = y as usize * self.stride;
        &mut self.data[start..start + self.width as usize]
    }
}

/// Pixels the renderer owns: width × height, row by row (no padding).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RasterTarget {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<Pixel>,
}

impl RasterTarget {
    pub fn new(width: i32, height: i32) -> Self {
        let mut t = RasterTarget::default();
        t.resize(width, height);
        t
    }
    pub fn resize(&mut self, w: i32, h: i32) {
        self.width = w.max(0);
        self.height = h.max(0);
        self.pixels.clear();
        self.pixels
            .resize(self.width as usize * self.height as usize, Pixel::default());
    }
    pub fn at(&self, x: i32, y: i32) -> Pixel {
        self.pixels[y as usize * self.width as usize + x as usize]
    }
    pub fn at_mut(&mut self, x: i32, y: i32) -> &mut Pixel {
        &mut self.pixels[y as usize * self.width as usize + x as usize]
    }
    pub fn fill(&mut self, p: Pixel) {
        self.pixels.fill(p);
    }
    /// Its pixels as a view (rows without padding).
    pub fn view(&mut self) -> RasterView<'_> {
        let (width, height) = (self.width, self.height);
        RasterView {
            data: &mut self.pixels,
            width,
            height,
            stride: width as usize,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RasterStats {
    /// Drawn (not entirely outside, nor entirely under a later opaque quad).
    pub primitives: usize,
    /// Pixels a primitive was evaluated at.
    pub pixels_touched: usize,
}

// ---- Pixels and paint ---------------------------------------------------------------------------

/// Coverage of a pixel whose centre lies `d` from an edge (negative inside): anti-aliasing over
/// one pixel.
#[inline]
fn coverage(d: f32) -> f32 {
    clamp01(0.5 - d)
}

/// A premultiplied colour scaled to 0–255, the unit of the target's bytes.
#[derive(Clone, Copy, Debug, Default)]
struct Paint {
    r: f32,
    g: f32,
    b: f32,
    a: f32,
}

impl std::ops::Mul<f32> for Paint {
    type Output = Paint;
    #[inline]
    fn mul(self, s: f32) -> Paint {
        Paint {
            r: self.r * s,
            g: self.g * s,
            b: self.b * s,
            a: self.a * s,
        }
    }
}
impl std::ops::Add for Paint {
    type Output = Paint;
    #[inline]
    fn add(self, o: Paint) -> Paint {
        Paint {
            r: self.r + o.r,
            g: self.g + o.g,
            b: self.b + o.b,
            a: self.a + o.a,
        }
    }
}

/// Premultiplied in [0, 1] first, then scaled.
fn paint_of(c: Color) -> Paint {
    let p = premul(c);
    Paint {
        r: p.r * 255.0,
        g: p.g * 255.0,
        b: p.b * 255.0,
        a: p.a * 255.0,
    }
}

fn paint_of_premul(c: PremulColor) -> Paint {
    let a = clamp01(c.a);
    let channel = |v: f32| (if v > 0.0 { fmin(v, a) } else { 0.0 }) * 255.0;
    Paint {
        r: channel(c.r),
        g: channel(c.g),
        b: channel(c.b),
        a: a * 255.0,
    }
}

#[inline]
fn lerp(x: &Paint, y: &Paint, t: f32) -> Paint {
    Paint {
        r: x.r + (y.r - x.r) * t,
        g: x.g + (y.g - x.g) * t,
        b: x.b + (y.b - x.b) * t,
        a: x.a + (y.a - x.a) * t,
    }
}

/// Rounded to the nearest byte; NaN gives 0. The C++'s `int((v > 0 ? min(v, 255) : 0) + 0.5)`
/// in one conversion: Rust's float → u8 saturates (and gives 0 for NaN), which is that clamp, and
/// it vectorizes.
#[inline(always)]
fn to8(v: f32) -> u32 {
    (v + 0.5) as u8 as u32
}

#[inline]
fn pack(p: Pixel) -> u32 {
    u32::from_le_bytes([p.r, p.g, p.b, p.a])
}

#[inline]
fn unpack(v: u32) -> Pixel {
    let [r, g, b, a] = v.to_le_bytes();
    Pixel { r, g, b, a }
}

/// Every byte of x × m / 255, rounded (m ≤ 255): (t + t / 256 + 128) / 256 is exact for 8-bit
/// products, and the 16-bit fields never carry into each other.
#[inline]
fn scale(x: u32, m: u32) -> u32 {
    let mut rb = (x & 0x00ff_00ff).wrapping_mul(m).wrapping_add(0x0080_0080);
    rb = ((rb.wrapping_add((rb >> 8) & 0x00ff_00ff)) >> 8) & 0x00ff_00ff;
    let mut ag = ((x >> 8) & 0x00ff_00ff)
        .wrapping_mul(m)
        .wrapping_add(0x0080_0080);
    ag = (ag.wrapping_add((ag >> 8) & 0x00ff_00ff)) & 0xff00_ff00;
    rb | ag
}

/// Source-over, s + d × (1 − s.a), of a source whose channels are ≤ its alpha.
#[inline]
fn over_packed(d: u32, s: u32) -> u32 {
    s.wrapping_add(scale(d, 255 - (s >> 24)))
}

/// A paint as bytes, its channels kept ≤ its alpha.
#[inline]
fn packed(p: &Paint) -> u32 {
    let a = to8(p.a);
    to8(p.r).min(a) | to8(p.g).min(a) << 8 | to8(p.b).min(a) << 16 | a << 24
}

/// The C++'s to8(c × 255) on eight coverages: v > 0 ? min(v, 255) : 0 (NaN: 0), + 0.5,
/// truncated — each step rounded as the scalar one is.
#[inline(always)]
fn to8x8(c: f32x8) -> i32x8 {
    let v = c * f32x8::splat(255.0);
    let zero = f32x8::splat(0.0);
    let clamped = v
        .simd_gt(zero)
        .select(v.fast_min(f32x8::splat(255.0)), zero);
    (clamped + f32x8::splat(0.5)).fast_trunc_int()
}

/// Coverages in [0, 1] as bytes, sixteen at a time: coverage8() exactly, in vector instructions
/// (the bytes packed as the C++'s vectorized loop packs them).
#[inline(always)]
fn coverages8(alpha: &[f32], out: &mut [u8]) {
    let (a16, a_rest) = alpha.as_chunks::<16>();
    let (o16, o_rest) = out.as_chunks_mut::<16>();
    for (a, o) in a16.iter().zip(o16.iter_mut()) {
        let lo = to8x8(f32x8::new(a[..8].try_into().expect("8")));
        let hi = to8x8(f32x8::new(a[8..].try_into().expect("8")));
        let bytes = u8x16::narrow_i16x8(
            i16x8::from_i32x8_saturate(lo),
            i16x8::from_i32x8_saturate(hi),
        );
        *o = bytes.to_array();
    }
    for (c, &v) in o_rest.iter_mut().zip(a_rest) {
        *c = coverage8(v) as u8;
    }
}

/// Coverage in [0, 1] as the multiplier of scale().
#[inline]
fn coverage8(c: f32) -> u32 {
    to8(c * 255.0)
}

fn solid(s: &Paint) -> Pixel {
    unpack(packed(s))
}

/// For an opaque `s` it is solid(s) exactly, for a zero `s` d.
#[inline]
fn over(d: Pixel, s: &Paint) -> Pixel {
    unpack(over_packed(pack(d), packed(s)))
}

/// Eight 16-bit lanes, two pixels: the C++'s vector path (`U16x8`), through `wide`'s safe SIMD
/// (SSE2 on x86-64, NEON on ARM, WebAssembly's SIMD128) — the same arithmetic as scale() and
/// over_packed(), so the same bytes.
#[inline(always)]
fn scale_v(x: u16x8, m: u16x8) -> u16x8 {
    let t = x * m + u16x8::splat(128);
    (t + t.unbounded_shr_scalar(8)).unbounded_shr_scalar(8)
}

/// Each pixel's alpha in its four lanes: on x86-64 two shuffles, as the C++'s shufflevector
/// compiles (pshuflw, pshufhw; SSE2 is x86-64's baseline).
#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn alpha_v(s: u16x8) -> u16x8 {
    use safe_arch::{m128i, shuffle_ai_i16_h64all_m128i, shuffle_ai_i16_l64all_m128i};
    let v: m128i = bytemuck::cast(s);
    bytemuck::cast(shuffle_ai_i16_h64all_m128i::<0xff>(
        shuffle_ai_i16_l64all_m128i::<0xff>(v),
    ))
}

/// Each pixel's alpha in its four lanes.
#[cfg(not(target_arch = "x86_64"))]
#[inline(always)]
fn alpha_v(s: u16x8) -> u16x8 {
    use wide::u64x2;
    let a: u64x2 = bytemuck::cast::<u16x8, u64x2>(s).unbounded_shr_scalar(48);
    let b = a | a.unbounded_shl_scalar(16);
    bytemuck::cast(b | b.unbounded_shl_scalar(32))
}

/// Source-over of two premultiplied sources onto two pixels.
#[inline(always)]
fn over_v(d: u16x8, s: u16x8) -> u16x8 {
    s + scale_v(d, u16x8::splat(255) - alpha_v(s))
}

/// Four coverages spread over two pixels' lanes each: [c0 ×4, c1 ×4] and [c2 ×4, c3 ×4]. On
/// x86-64 by unpacking in registers, as the C++'s vector literal compiles (a literal of eight lanes
/// is eight stores and a load, which stalls).
#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn spread4(cov: [u8; 4]) -> (u16x8, u16x8) {
    use safe_arch::*;
    let v = set_i32_m128i_s(i32::from_le_bytes(cov));
    let w = unpack_low_i8_m128i(v, zeroed_m128i());
    let d = unpack_low_i16_m128i(w, w);
    (
        bytemuck::cast(unpack_low_i32_m128i(d, d)),
        bytemuck::cast(unpack_high_i32_m128i(d, d)),
    )
}

#[cfg(not(target_arch = "x86_64"))]
#[inline(always)]
fn spread4(cov: [u8; 4]) -> (u16x8, u16x8) {
    let [c0, c1, c2, c3] = cov.map(u16::from);
    (
        u16x8::new([c0, c0, c0, c0, c1, c1, c1, c1]),
        u16x8::new([c2, c2, c2, c2, c3, c3, c3, c3]),
    )
}

/// Four pixels as sixteen bytes, the two halves of eight lanes each, and back.
#[inline(always)]
fn four(bytes: &mut [u8; 16], f: impl FnOnce(u16x8, u16x8) -> (u16x8, u16x8)) {
    let d = u8x16::new(*bytes);
    let (lo, hi) = f(u16x8::from_u8x16_low(d), u16x8::from_u8x16_high(d));
    *bytes = u8x16::narrow_i16x8(bytemuck::cast(lo), bytemuck::cast(hi)).to_array();
}

/// An opaque run: eight pixels a store (a short run's last four overlapping), as the C++ does.
#[inline(always)]
fn fill(run: &mut [Pixel], p: Pixel) {
    let n = run.len();
    if !(4..64).contains(&n) {
        run.fill(p);
        return;
    }
    let eight = [p; 8];
    let mut x = 0;
    while x + 8 <= n {
        run[x..x + 8].copy_from_slice(&eight);
        x += 8;
    }
    if x + 4 <= n {
        run[x..x + 4].copy_from_slice(&eight[..4]);
    }
    run[n - 4..].copy_from_slice(&eight[..4]);
}

/// The packed source in two pixels' lanes.
#[inline(always)]
fn twice(s: u32) -> u16x8 {
    let [r, g, b, a] = s.to_le_bytes().map(u16::from);
    u16x8::new([r, g, b, a, r, g, b, a])
}

/// One packed source over a run of pixels: opaque runs are plain stores.
#[inline]
fn blend_packed(row: &mut [Pixel], x0: i32, x1: i32, s: u32) {
    if x0 >= x1 {
        return;
    }
    let alpha = s >> 24;
    if alpha == 0 {
        return; // (and so every channel)
    }
    let run = &mut row[x0 as usize..x1 as usize];
    if alpha == 255 {
        fill(run, unpack(s));
        return;
    }
    let m = 255 - alpha;
    let bytes: &mut [u8] = bytemuck::cast_slice_mut(run);
    let (chunks, rest) = bytes.as_chunks_mut::<16>();
    if !chunks.is_empty() {
        let source = twice(s);
        let keep = u16x8::splat(m as u16);
        for c in chunks {
            four(c, |lo, hi| {
                (source + scale_v(lo, keep), source + scale_v(hi, keep))
            });
        }
    }
    for p in rest.as_chunks_mut::<4>().0 {
        *p = s
            .wrapping_add(scale(u32::from_le_bytes(*p), m))
            .to_le_bytes();
    }
}

/// A packed paint scaled by 8-bit coverage per pixel (glyphs; coverage 0 leaves a pixel as it is).
#[inline]
fn blend_coverage8(dst: &mut [Pixel], paint: u32, coverage: &[u8]) {
    let n = dst.len().min(coverage.len());
    let bytes: &mut [u8] = bytemuck::cast_slice_mut(&mut dst[..n]);
    let (chunks, rest) = bytes.as_chunks_mut::<16>();
    let (covers, cover_rest) = coverage[..n].as_chunks::<4>();
    let source = twice(paint);
    let blend = |c: &mut [u8; 16], cov: &[u8; 4]| {
        let (m_lo, m_hi) = spread4(*cov);
        four(c, |lo, hi| {
            (
                over_v(lo, scale_v(source, m_lo)),
                over_v(hi, scale_v(source, m_hi)),
            )
        });
    };
    for (c, cov) in chunks.iter_mut().zip(covers) {
        blend(c, cov);
    }
    // The last one to three pixels (a glyph's row is short: its tail is much of it): two at a
    // time as the C++ does, then one.
    let (pairs, last) = rest.as_chunks_mut::<8>();
    let (cover_pairs, cover_last) = cover_rest.as_chunks::<2>();
    for (p, cov) in pairs.iter_mut().zip(cover_pairs) {
        let mut b = [0u8; 16];
        b[..8].copy_from_slice(p);
        let d = u16x8::from_u8x16_low(u8x16::new(b));
        let (m, _) = spread4([cov[0], cov[1], 0, 0]);
        let r: i16x8 = bytemuck::cast(over_v(d, scale_v(source, m)));
        p.copy_from_slice(&u8x16::narrow_i16x8(r, r).to_array()[..8]);
    }
    for (p, &c) in last.as_chunks_mut::<4>().0.iter_mut().zip(cover_last) {
        *p = over_packed(u32::from_le_bytes(*p), scale(paint, c as u32)).to_le_bytes();
    }
}

/// A paint scaled per pixel by `alpha` in [0, 1]: shadows, paths, waves.
fn blend_alpha(dst: &mut [Pixel], paint: &Paint, alpha: &[f32]) {
    let p = packed(paint);
    const CHUNK: usize = 64;
    let mut coverage = [0u8; CHUNK];
    for (d, a) in dst.chunks_mut(CHUNK).zip(alpha.chunks(CHUNK)) {
        coverages8(a, &mut coverage[..a.len()]);
        blend_coverage8(d, p, &coverage[..a.len()]);
    }
}

// ---- Rounded rectangles -------------------------------------------------------------------------

/// A rounded rectangle on one pixel row: everything of the signed distance that does not depend
/// on x.
#[derive(Clone, Copy, Debug, Default)]
struct ShapeRow {
    cx: f32,
    hw: f32,
    /// Vertical distance to the straight edge (negative inside).
    dy: f32,
    /// The corner radius of this row's left and right half.
    rl: f32,
    rr: f32,
    /// Coverage of the row's middle, where only `dy` counts: no pixel of the row gets more.
    plateau: f32,
}

impl ShapeRow {
    /// GPUI's quad_sdf: the corner's circle where both distances point outside it, the straight
    /// edges elsewhere (and a square corner for radius 0).
    #[inline]
    fn sdf(&self, px: f32) -> f32 {
        let dx = (px - self.cx).abs() - self.hw;
        let r = if px < self.cx { self.rl } else { self.rr };
        let vx = dx + r;
        let vy = self.dy + r;
        if r > 0.0 && vx > 0.0 && vy > 0.0 {
            return (vx * vx + vy * vy).sqrt() - r;
        }
        fmax(dx, self.dy)
    }

    /// Fully covered in the middle and no corner reaching this row.
    fn straight(&self) -> bool {
        self.plateau >= 1.0
            && !(self.rl > 0.0 && self.dy + self.rl > 0.0)
            && !(self.rr > 0.0 && self.dy + self.rr > 0.0)
    }

    /// How far from cx, on the side with radius r, a pixel's centre may lie and still be covered
    /// (`reach`), and lie and be exactly at the plateau (`flat`).
    fn extents(&self, r: f32) -> (f32, f32) {
        let vy = self.dy + r;
        if r > 0.0 && vy > 0.0 {
            let outer = r + 0.5;
            let inner = r - 0.5;
            let reach = self.hw - r + fmax(0.0, outer * outer - vy * vy).sqrt();
            let flat = if self.plateau >= 1.0 {
                self.hw - r + fmax(0.0, inner * inner - vy * vy).sqrt()
            } else {
                self.hw - r
            };
            (reach, flat)
        } else {
            let flat = if self.plateau >= 1.0 {
                self.hw - 0.5
            } else {
                self.hw + self.dy
            };
            (self.hw + 0.5, flat)
        }
    }
}

/// The pixels of one row of a rounded rectangle within [x0, x1): [lo, hi) may be covered,
/// [p0, p1) are at the row's plateau.
#[derive(Clone, Copy, Debug, Default)]
struct RowSpans {
    lo: i32,
    p0: i32,
    p1: i32,
    hi: i32,
}

fn spans_of(s: &ShapeRow, x0: i32, x1: i32) -> RowSpans {
    if !(s.plateau > 0.0) {
        return RowSpans {
            lo: x0,
            p0: x0,
            p1: x0,
            hi: x0,
        };
    }
    let (reach_l, flat_l) = s.extents(s.rl);
    let (reach_r, flat_r) = if s.rr == s.rl {
        (reach_l, flat_l)
    } else {
        s.extents(s.rr)
    };
    let at = |x: i32| coverage(s.sdf(x as f32 + 0.5));
    // A bound is checked only when a pixel's centre lies within float's error of the geometry's
    // answer.
    let eps = 1e-3 + 1e-6 * (s.cx.abs() + s.hw);
    let left = s.cx - reach_l;
    let right = s.cx + reach_r;
    let flat0 = s.cx - flat_l;
    let flat1 = s.cx + flat_r;
    let mut r = RowSpans {
        lo: (floor_in(left - 0.5, x0 - 1, x1) + 1).min(x1),
        ..Default::default()
    };
    if left - (r.lo as f32 - 0.5) <= eps {
        while r.lo > x0 && at(r.lo - 1) > 0.0 {
            r.lo -= 1;
        }
    }
    r.hi = ceil_in(right - 0.5, r.lo, x1);
    if r.hi as f32 + 0.5 - right <= eps {
        while r.hi < x1 && at(r.hi) > 0.0 {
            r.hi += 1;
        }
    }
    r.p0 = ceil_in(flat0 - 0.5, r.lo, r.hi);
    if r.p0 as f32 + 0.5 - flat0 <= eps {
        while r.p0 < r.hi && at(r.p0) < s.plateau {
            r.p0 += 1;
        }
    }
    r.p1 = (floor_in(flat1 - 0.5, r.p0 - 1, r.hi - 1) + 1).max(r.p0);
    if flat1 - (r.p1 as f32 - 0.5) <= eps {
        while r.p1 > r.p0 && at(r.p1 - 1) < s.plateau {
            r.p1 -= 1;
        }
    }
    r
}

/// What a row walk does with the pixels near an edge and with the run at the plateau.
trait RowVisitor {
    fn edge(&mut self, x: i32, coverage: f32);
    fn span(&mut self, a: i32, b: i32, plateau: f32);
}

#[inline]
fn walk_row(s: &ShapeRow, x0: i32, x1: i32, v: &mut impl RowVisitor) {
    let r = spans_of(s, x0, x1);
    for x in r.lo..r.p0 {
        v.edge(x, coverage(s.sdf(x as f32 + 0.5)));
    }
    if r.p0 < r.p1 {
        v.span(r.p0, r.p1, s.plateau);
    }
    for x in r.p1..r.hi {
        v.edge(x, coverage(s.sdf(x as f32 + 0.5)));
    }
}

#[derive(Clone, Copy, Debug)]
struct RoundedRect {
    cx: f32,
    cy: f32,
    hw: f32,
    hh: f32,
    radii: Corners,
    empty: bool,
}

impl Default for RoundedRect {
    fn default() -> Self {
        RoundedRect {
            cx: 0.0,
            cy: 0.0,
            hw: 0.0,
            hh: 0.0,
            radii: Corners::default(),
            empty: true,
        }
    }
}

impl RoundedRect {
    fn of(r: &Rect, radii: Corners) -> RoundedRect {
        if r.is_empty() {
            return RoundedRect::default();
        }
        let hw = r.width() / 2.0;
        let hh = r.height() / 2.0;
        RoundedRect {
            hw,
            hh,
            cx: r.left() + hw,
            cy: r.top() + hh,
            radii,
            empty: false,
        }
    }

    #[inline]
    fn row(&self, py: f32) -> ShapeRow {
        if self.empty {
            return ShapeRow::default();
        }
        let upper = py < self.cy;
        let dy = (py - self.cy).abs() - self.hh;
        ShapeRow {
            cx: self.cx,
            hw: self.hw,
            dy,
            rl: if upper {
                self.radii.top_left
            } else {
                self.radii.bottom_left
            },
            rr: if upper {
                self.radii.top_right
            } else {
                self.radii.bottom_right
            },
            plateau: coverage(dy),
        }
    }
}

// ---- Frame state --------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default)]
struct Tap {
    /// The two texels (indices) a sample mixes, and the weight of the second.
    i0: i32,
    i1: i32,
    f: f32,
}

/// One paint over the pixels [x0, x1) of a row: a recorded row of a quad, replayed for every row
/// that is the same.
#[derive(Clone, Copy, Debug, Default)]
struct SpanOp {
    x0: i32,
    x1: i32,
    source: u32,
}

#[inline(always)]
fn apply(row: &mut [Pixel], x0: i32, x1: i32, source: u32) {
    if x1 - x0 == 1 {
        let p = &mut row[x0 as usize];
        *p = unpack(if source >> 24 == 255 {
            source
        } else {
            over_packed(pack(*p), source)
        });
    } else {
        blend_packed(row, x0, x1, source);
    }
}

fn replay(row: &mut [Pixel], ops: &[SpanOp]) {
    for op in ops {
        apply(row, op.x0, op.x1, op.source);
    }
}

/// Reused by every primitive of a frame: nothing is allocated per pixel or per primitive once the
/// buffers have grown.
#[derive(Default)]
struct Scratch {
    columns: Vec<f32>,
    columns2: Vec<f32>,
    columns3: Vec<f32>,
    alpha: Vec<f32>,
    bytes: Vec<u8>,
    slots: Vec<i32>,
    taps: Vec<Tap>,
    ops: Vec<SpanOp>,
    /// Per row of a quad: [begin, end) of its recorded ops.
    row_ops: Vec<u32>,
    rasterizer: CoverageRasterizer,
    coverage: Vec<f32>,
}

struct Context<'v, 'a> {
    target: &'v mut RasterView<'a>,
    atlas: &'v Atlas,
    /// The whole target: what limit_to() measures against, the same with any damage.
    full: IRect,
    scratch: Scratch,
}

// ---- Quads --------------------------------------------------------------------------------------

/// The colour of a quad's pixel. A pixel is covered `co` by the quad and `ci` (≤ co) of it by the
/// inside of the border; the fill lies under the whole quad, the border over it in the band
/// between. Mixed by area in premultiplied space.
#[derive(Clone, Copy, Debug, Default)]
struct QuadPaint {
    fill: Paint,
    fill2: Paint,
    gradient: bool,
    gx: f32,
    gy: f32,
    g0: f32,
    border: Paint,
    /// The fill's share under the border: 1 − the border's alpha.
    keep: f32,
}

impl QuadPaint {
    #[inline]
    fn row_t(&self, py: f32) -> f32 {
        self.gy * py + self.g0
    }
    #[inline]
    fn fill_at(&self, px: f32, row_t: f32) -> Paint {
        if self.gradient {
            lerp(&self.fill, &self.fill2, clamp01(self.gx * px + row_t))
        } else {
            self.fill
        }
    }
    #[inline]
    fn shade(&self, f: &Paint, co: f32, ci: f32) -> Paint {
        let wb = co - ci;
        let wf = ci + self.keep * wb;
        Paint {
            r: f.r * wf + self.border.r * wb,
            g: f.g * wf + self.border.g * wb,
            b: f.b * wf + self.border.b * wb,
            a: f.a * wf + self.border.a * wb,
        }
    }
}

/// The last row of the straight band that starts at row `first` (≤ `limit`).
fn band_last_row(outer: &RoundedRect, inner: Option<&RoundedRect>, first: i32, limit: i32) -> i32 {
    let bottom =
        |r: &RoundedRect| r.cy + r.hh - fmax(0.5, fmax(r.radii.bottom_left, r.radii.bottom_right));
    let mut lowest = bottom(outer);
    if let Some(inner) = inner {
        lowest = fmin(lowest, bottom(inner));
    }
    // Rows y with y + 0.5 ≤ lowest.
    floor_in(lowest - 0.5, first, limit)
}

/// A run of a gradient fill, each pixel `wf` of the fill and `wb` of the border.
fn gradient_span(row: &mut [Pixel], a: i32, b: i32, p: &QuadPaint, row_t: f32, wf: f32, wb: f32) {
    if a >= b {
        return;
    }
    let (from, to, gx) = (p.fill, p.fill2, p.gx);
    let border = p.border * wb;
    for (x, px) in (a..b).zip(&mut row[a as usize..b as usize]) {
        let f = lerp(&from, &to, clamp01(gx * (x as f32 + 0.5) + row_t));
        *px = over(*px, &(f * wf + border));
    }
}

/// One row of a quad: its pixels near the edges and its runs, painted or recorded.
struct QuadRow<'r> {
    row: &'r mut [Pixel],
    ops: &'r mut Vec<SpanOp>,
    recording: bool,
    paint: &'r QuadPaint,
    row_t: f32,
    border: bool,
    inner: ShapeRow,
}

impl QuadRow<'_> {
    #[inline(always)]
    fn emit(&mut self, a: i32, b: i32, p: &Paint) {
        if self.recording {
            self.ops.push(SpanOp {
                x0: a,
                x1: b,
                source: packed(p),
            });
        } else {
            apply(self.row, a, b, packed(p));
        }
    }
    #[inline(always)]
    fn pixel(&mut self, x: i32, co: f32, ci: f32) {
        let p = self
            .paint
            .shade(&self.paint.fill_at(x as f32 + 0.5, self.row_t), co, ci);
        self.emit(x, x + 1, &p);
    }
    #[inline(always)]
    fn run(&mut self, a: i32, b: i32, co: f32, ci: f32) {
        if a >= b {
            return;
        }
        if !self.paint.gradient {
            let p = self.paint.shade(&self.paint.fill, co, ci);
            self.emit(a, b, &p);
            return;
        }
        let wb = co - ci;
        gradient_span(
            self.row,
            a,
            b,
            self.paint,
            self.row_t,
            ci + self.paint.keep * wb,
            wb,
        );
    }
    #[inline(always)]
    fn inner_edge(&mut self, x: i32, co: f32) {
        let ci = fmin(co, coverage(self.inner.sdf(x as f32 + 0.5)));
        self.pixel(x, co, ci);
    }
}

impl RowVisitor for QuadRow<'_> {
    #[inline(always)]
    fn edge(&mut self, x: i32, co: f32) {
        if !(co > 0.0) {
            return;
        }
        let mut ci = co;
        if self.border {
            ci = if self.inner.plateau > 0.0 {
                fmin(co, coverage(self.inner.sdf(x as f32 + 0.5)))
            } else {
                0.0
            };
        }
        self.pixel(x, co, ci);
    }

    #[inline(always)]
    fn span(&mut self, a: i32, b: i32, co: f32) {
        if !self.border {
            self.run(a, b, co, co);
            return;
        }
        if !(self.inner.plateau > 0.0) {
            // A row of the top or bottom border.
            self.run(a, b, co, 0.0);
            return;
        }
        // Beyond the inner edge's reach: border only.
        let r = spans_of(&self.inner, a, b);
        self.run(a, r.lo, co, 0.0);
        for x in r.lo..r.p0 {
            self.inner_edge(x, co);
        }
        let plateau = self.inner.plateau;
        self.run(r.p0, r.p1, co, fmin(co, plateau));
        for x in r.p1..r.hi {
            self.inner_edge(x, co);
        }
        self.run(r.hi, b, co, 0.0);
    }
}

fn draw_quad(cx: &mut Context, q: &Quad, clip: &IRect) -> usize {
    if q.bounds.is_empty() {
        return 0;
    }
    let region = pixels_covering(&q.bounds, clip);
    if region.is_empty() {
        return 0;
    }
    let mut paint = QuadPaint {
        fill: paint_of(q.background.color),
        ..Default::default()
    };
    paint.fill2 = paint.fill;
    if q.background.kind == BackgroundKind::LinearGradient {
        paint.fill2 = paint_of(q.background.color2);
        paint.gradient = true;
        let line = gradient_line(&q.bounds, q.background.angle);
        paint.gx = line.gx;
        paint.gy = line.gy;
        paint.g0 = line.g0;
    }
    let widths = clamp_widths(&q.border_widths);
    paint.border = paint_of(q.border_color);
    let border = paint.border.a > 0.0 && !widths.is_zero();
    if !border {
        paint.border = Paint::default();
    }
    paint.keep = (255.0 - paint.border.a) * (1.0 / 255.0);
    if !border && !(paint.fill.a > 0.0) && !(paint.fill2.a > 0.0) {
        return 0;
    }

    let radii = clamp_radii(&q.corner_radii, q.bounds.size);
    let max_width = fmax(
        fmax(widths.top, widths.right),
        fmax(widths.bottom, widths.left),
    );
    let geometry = limit_to(&q.bounds, &cx.full, radii.max() + max_width + 2.0);
    let outer = RoundedRect::of(&geometry, radii);
    // The inner edge: the bounds inset by the widths, its radii the outer ones less the larger
    // adjacent width (and no more than half the inner rectangle's shorter side).
    let inner_rect = geometry.inset(&widths);
    let inner_radii = clamp_radii(
        &Corners::new(
            radii.top_left - fmax(widths.top, widths.left),
            radii.top_right - fmax(widths.top, widths.right),
            radii.bottom_right - fmax(widths.bottom, widths.right),
            radii.bottom_left - fmax(widths.bottom, widths.left),
        ),
        inner_rect.size,
    );
    let inner = if border {
        RoundedRect::of(&inner_rect, inner_radii)
    } else {
        RoundedRect::default()
    };

    // Rows of the straight middle are all the same: the first one is recorded as spans of
    // finished paint and replayed for the others. A quad symmetric about its horizontal middle
    // line, on the pixel grid, has its bottom rows the same as its top ones: those are recorded
    // too and replayed mirrored.
    const NOT_RECORDED: u32 = !0;
    let mut ops = std::mem::take(&mut cx.scratch.ops);
    let mut row_ops = std::mem::take(&mut cx.scratch.row_ops);
    ops.clear();
    let mut band_begin = NOT_RECORDED;
    let mut band_end = 0u32;
    let twice_middle = 2.0 * outer.cy;
    let mirrored = !paint.gradient
        && radii.top_left == radii.bottom_left
        && radii.top_right == radii.bottom_right
        && (!border
            || (inner.cy == outer.cy
                && inner_radii.top_left == inner_radii.bottom_left
                && inner_radii.top_right == inner_radii.bottom_right))
        && twice_middle.abs() < 1e7
        && twice_middle == (twice_middle as i32) as f32;
    let mirror = if mirrored { twice_middle as i32 - 1 } else { 0 }; // rows y and mirror − y are the same
    if mirrored {
        row_ops.clear();
        row_ops.resize(2 * (region.y1 - region.y0) as usize, NOT_RECORDED);
    }
    let mut y = region.y0;
    while y < region.y1 {
        let py = y as f32 + 0.5;
        let o = outer.row(py);
        if !(o.plateau > 0.0) {
            y += 1;
            continue;
        }
        let inn = inner.row(py);
        let same = !paint.gradient && o.straight() && (!border || inn.straight());
        if same && band_begin != NOT_RECORDED {
            replay(
                cx.target.row(y),
                &ops[band_begin as usize..band_end as usize],
            );
            y += 1;
            continue;
        }
        let twin = mirror - y;
        if mirrored && twin < y && twin >= region.y0 {
            let t = 2 * (twin - region.y0) as usize;
            if row_ops[t] != NOT_RECORDED {
                replay(
                    cx.target.row(y),
                    &ops[row_ops[t] as usize..row_ops[t + 1] as usize],
                );
                y += 1;
                continue;
            }
        }
        // Rows are recorded where they will be replayed: the band's first one, and the upper
        // half's rows of a mirrored quad whose twin is drawn too.
        let recording = same || (mirrored && twin > y && twin < region.y1);
        let begin = ops.len() as u32;
        {
            let mut row = QuadRow {
                row: cx.target.row(y),
                ops: &mut ops,
                recording,
                paint: &paint,
                row_t: paint.row_t(py),
                border,
                inner: inn,
            };
            walk_row(&o, region.x0, region.x1, &mut row);
        }
        if recording {
            let end = ops.len() as u32;
            let recorded = &ops[begin as usize..end as usize];
            if same {
                band_begin = begin;
                band_end = end;
                replay(cx.target.row(y), recorded);
                // The band runs down to where a lower corner (or the lower edge's anti-aliasing)
                // reaches a row, outside or inside the border; its last row checked like any.
                let mut last = band_last_row(
                    &outer,
                    if border { Some(&inner) } else { None },
                    y,
                    region.y1 - 1,
                );
                let same_at = |yy: i32| {
                    let pyy = yy as f32 + 0.5;
                    outer.row(pyy).straight() && (!border || inner.row(pyy).straight())
                };
                while last > y && !same_at(last) {
                    last -= 1;
                }
                for yy in y + 1..=last {
                    replay(cx.target.row(yy), recorded);
                }
                y = last + 1;
                continue;
            }
            row_ops[2 * (y - region.y0) as usize] = begin;
            row_ops[2 * (y - region.y0) as usize + 1] = end;
            replay(cx.target.row(y), recorded);
        }
        y += 1;
    }
    cx.scratch.ops = ops;
    cx.scratch.row_ops = row_ops;
    region.area()
}

// ---- Shadows ------------------------------------------------------------------------------------

/// Below this blur a shadow is drawn as a sharp rounded rectangle (σ → 0 would divide by zero).
const MIN_BLUR: f32 = 0.01;

/// The error function, Abramowitz & Stegun 7.1.27 (as GPUI's shader): within 5e-4, monotonic, and
/// exactly ±1 in float from |v| ≈ 5.6 on.
#[inline]
fn erf_approx(v: f32) -> f32 {
    let a = v.abs();
    let r1 = 1.0 + (0.278393 + (0.230389 + (0.000972 + 0.078108 * a) * a) * a) * a;
    let r2 = r1 * r1;
    (1.0 - 1.0 / (r2 * r2)).copysign(v)
}

/// A box of half-width `c` blurred along x, at `x` from its centre (k = √½ / σ).
#[inline]
fn blur_along_x(x: f32, c: f32, k: f32) -> f32 {
    0.5 * (erf_approx((x + c) * k) - erf_approx((x - c) * k))
}

const SHADOW_SAMPLES: usize = 4;

fn draw_shadow(cx: &mut Context, s: &Shadow, clip: &IRect) -> usize {
    if s.bounds.is_empty() {
        return 0;
    }
    let color = paint_of(s.color);
    if !(color.a > 0.0) {
        return 0;
    }
    let radii = clamp_radii(&s.corner_radii, s.bounds.size);
    if !(s.blur_radius >= MIN_BLUR) {
        let sharp = Quad {
            bounds: s.bounds,
            background: Background::solid(s.color),
            corner_radii: radii,
            ..Default::default()
        };
        return draw_quad(cx, &sharp, clip);
    }
    let sigma = s.blur_radius / 2.0;
    let reach = 3.0 * sigma;
    let region = pixels_covering(&s.bounds.dilated(reach), clip);
    if region.is_empty() {
        return 0;
    }
    let geometry = limit_to(&s.bounds, &cx.full, radii.max() + 6.0 * sigma + 2.0);
    let hw = geometry.width() / 2.0;
    let hh = geometry.height() / 2.0;
    let cxs = geometry.left() + hw;
    let cys = geometry.top() + hh;
    let k = std::f32::consts::SQRT_2 / 2.0 / sigma;
    let norm = 1.0 / ((2.0 * std::f32::consts::PI).sqrt() * sigma);
    // From |v| ≈ 5.6 on erf_approx(v) is ±1 exactly: one erf per sample is enough beyond this.
    const SATURATED: f32 = 6.5;

    // The blur along x of the box's straight part, per column; the pixels' x from the centre.
    let nx = (region.x1 - region.x0) as usize;
    let mut straight = std::mem::take(&mut cx.scratch.columns);
    let mut offsets = std::mem::take(&mut cx.scratch.columns2);
    let mut alpha = std::mem::take(&mut cx.scratch.alpha);
    let mut coverage_rows = std::mem::take(&mut cx.scratch.bytes);
    let mut slots = std::mem::take(&mut cx.scratch.slots);
    straight.resize(nx, 0.0);
    offsets.resize(nx, 0.0);
    alpha.resize(nx, 0.0);
    for i in 0..nx {
        offsets[i] = (region.x0 + i as i32) as f32 + 0.5 - cxs;
        straight[i] = blur_along_x(offsets[i], hw, k);
    }
    // Columns left of `split` take the left corners.
    let split = (ceil_in(cxs - 0.5, region.x0, region.x1) - region.x0) as usize;

    // With the same radii above and below and the middle on the pixel grid, a row below the
    // middle is computed as its twin above (py negated), and so taken from the twin's coverage
    // when that was drawn in this call.
    let twice_middle = 2.0 * cys;
    let mirrored = radii.top_left == radii.bottom_left
        && radii.top_right == radii.bottom_right
        && twice_middle.abs() < 1e7
        && twice_middle == (twice_middle as i32) as f32;
    let mirror = if mirrored { twice_middle as i32 - 1 } else { 0 };
    let n_rows = (region.y1 - region.y0) as usize;
    if mirrored {
        slots.clear();
        slots.resize(n_rows, -1);
        coverage_rows.resize(nx * (n_rows.div_ceil(2) + 1), 0);
    } else {
        coverage_rows.resize(nx, 0);
    }
    let source = packed(&color);
    let mut used = 0i32;

    for y in region.y0..region.y1 {
        let mut py = y as f32 + 0.5 - cys;
        let twin = mirror - y;
        if mirrored && py > 0.0 {
            py = -py;
            if twin >= region.y0 && twin < y && slots[(twin - region.y0) as usize] >= 0 {
                let slot = slots[(twin - region.y0) as usize] as usize;
                let cached = &coverage_rows[slot * nx..(slot + 1) * nx];
                let row = &mut cx.target.row(y)[region.x0 as usize..region.x1 as usize];
                blend_coverage8(row, source, cached);
                continue;
            }
        }
        // GPUI's fs_shadow: the blur along y integrated with a few samples over the part of
        // [−3σ, 3σ] where the box is.
        let low = py - hh;
        let high = py + hh;
        let start = clamp_f(-reach, low, high);
        let end = clamp_f(reach, low, high);
        let step = (end - start) / SHADOW_SAMPLES as f32;
        if !(step > 0.0) {
            continue;
        }
        let mut weight = [0.0f32; SHADOW_SAMPLES];
        let mut offset = [0.0f32; SHADOW_SAMPLES];
        for i in 0..SHADOW_SAMPLES {
            let yi = start + step * (i as f32 + 0.5);
            let u = yi / sigma;
            weight[i] = norm * (-0.5 * u * u).exp() * step;
            offset[i] = py - yi;
        }
        let upper = py < 0.0;

        // alpha = Σ weight × the blur along x of the box's width at the sample's row: narrower
        // where the sample's row crosses a corner.
        let mut half = |a: usize, b: usize, corner: f32, left: bool| {
            if a >= b {
                return;
            }
            let mut straight_weight = 0.0f32;
            let mut curved = [0.0f32; SHADOW_SAMPLES];
            let mut curved_weight = [0.0f32; SHADOW_SAMPLES];
            let mut curves = 0;
            for i in 0..SHADOW_SAMPLES {
                let delta = fmin(hh - corner - offset[i].abs(), 0.0);
                if delta < 0.0 {
                    curved[curves] =
                        hw - corner + fmax(0.0, corner * corner - delta * delta).sqrt();
                    curved_weight[curves] = weight[i];
                    curves += 1;
                } else {
                    straight_weight += weight[i];
                }
            }
            let al = &mut alpha[a..b];
            let st = &straight[a..b];
            let px = &offsets[a..b];
            for j in 0..al.len() {
                al[j] = straight_weight * st[j];
            }
            for c in 0..curves {
                let w = curved_weight[c] * 0.5;
                let width = curved[c];
                if width * k >= SATURATED {
                    if left {
                        for j in 0..al.len() {
                            al[j] += w * (erf_approx((px[j] + width) * k) + 1.0);
                        }
                    } else {
                        for j in 0..al.len() {
                            al[j] += w * (1.0 - erf_approx((px[j] - width) * k));
                        }
                    }
                } else {
                    for j in 0..al.len() {
                        al[j] +=
                            w * (erf_approx((px[j] + width) * k) - erf_approx((px[j] - width) * k));
                    }
                }
            }
        };
        half(
            0,
            split,
            if upper {
                radii.top_left
            } else {
                radii.bottom_left
            },
            true,
        );
        half(
            split,
            nx,
            if upper {
                radii.top_right
            } else {
                radii.bottom_right
            },
            false,
        );
        let mut slot = 0usize;
        if mirrored && twin > y && twin < region.y1 {
            used += 1;
            slot = used as usize;
            slots[(y - region.y0) as usize] = used;
        }
        let cov = &mut coverage_rows[slot * nx..(slot + 1) * nx];
        coverages8(&alpha[..nx], cov);
        let row = &mut cx.target.row(y)[region.x0 as usize..region.x1 as usize];
        blend_coverage8(row, source, cov);
    }
    cx.scratch.columns = straight;
    cx.scratch.columns2 = offsets;
    cx.scratch.alpha = alpha;
    cx.scratch.bytes = coverage_rows;
    cx.scratch.slots = slots;
    region.area()
}

/// `std::clamp(v, lo, hi)` (lo ≤ hi here: the box's low and high edges).
#[inline]
fn clamp_f(v: f32, lo: f32, hi: f32) -> f32 {
    atrament_base::fclamp(v, lo, hi)
}

// ---- Monochrome sprites (glyphs) ----------------------------------------------------------------

fn draw_mono(cx: &mut Context, s: &MonochromeSprite, clip: &IRect) -> usize {
    let tile = &s.tile;
    if tile.is_empty() || tile.page as usize >= cx.atlas.pages().len() || s.bounds.is_empty() {
        return 0;
    }
    let atlas = cx.atlas;
    let page = &atlas.pages()[tile.page as usize];
    if page.kind != AtlasKind::Alpha {
        return 0;
    }
    let paint = paint_of(s.color);
    if !(paint.a > 0.0) {
        return 0;
    }
    let Some(at) = sprite_placement(tile, page.width, page.height, &s.bounds, clip) else {
        return 0;
    };
    let region = at.region;
    // Every texel blended, none skipped: coverage 0 leaves a pixel exactly as it was.
    let source = packed(&paint);
    let n = (region.x1 - region.x0) as usize;
    for y in region.y0..region.y1 {
        let texels = page.row((y as i64 - at.sy) as i32);
        let from = (region.x0 as i64 - at.sx) as usize;
        let row = &mut cx.target.row(y)[region.x0 as usize..region.x1 as usize];
        blend_coverage8(row, source, &texels[from..from + n]);
    }
    region.area()
}

// ---- Colour sprites and pictures ----------------------------------------------------------------

/// Premultiplied RGBA8 texels and the part of them that may be read: [x0, x1) × [y0, y1).
struct Texture<'t> {
    data: &'t [u8],
    /// Bytes per row.
    stride: usize,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

/// The two texels around `u` (texel i covers [i, i + 1)), clamped to the texture's edge.
#[inline]
fn tap_at(u: f32, lo: i32, hi: i32) -> Tap {
    let u = u - 0.5;
    let top = (hi - 1) as f32;
    let u = if u > lo as f32 {
        if u < top { u } else { top }
    } else {
        lo as f32
    };
    let i = u as i32; // u ≥ lo ≥ 0: truncation is floor
    Tap {
        i0: i,
        i1: (i + 1).min(hi - 1),
        f: u - i as f32,
    }
}

#[inline]
fn texel(row: &[u8], i: i32) -> Paint {
    let p = &row[i as usize * 4..i as usize * 4 + 4];
    Paint {
        r: p[0] as f32,
        g: p[1] as f32,
        b: p[2] as f32,
        a: p[3] as f32,
    }
}

#[inline]
fn bilinear(r0: &[u8], r1: &[u8], t: &Tap, fv: f32) -> Paint {
    let top = lerp(&texel(r0, t.i0), &texel(r0, t.i1), t.f);
    let bottom = lerp(&texel(r1, t.i0), &texel(r1, t.i1), t.f);
    lerp(&top, &bottom, fv)
}

/// Rec. 709 luma of premultiplied components (linear, so the premultiplication carries over).
#[inline]
fn grey(p: &Paint) -> Paint {
    let l = 0.2126 * p.r + 0.7152 * p.g + 0.0722 * p.b;
    Paint {
        r: l,
        g: l,
        b: l,
        a: p.a,
    }
}

struct ImageRow<'r> {
    row: &'r mut [Pixel],
    r0: &'r [u8],
    r1: &'r [u8],
    taps: &'r [Tap],
    x0: i32,
    fv: f32,
    alpha: f32,
    grayscale: bool,
}

impl ImageRow<'_> {
    #[inline]
    fn put(&mut self, x: i32, c: f32) {
        if !(c > 0.0) {
            return;
        }
        let mut p = bilinear(
            self.r0,
            self.r1,
            &self.taps[(x - self.x0) as usize],
            self.fv,
        ) * (c * self.alpha);
        if self.grayscale {
            p = grey(&p);
        }
        self.row[x as usize] = over(self.row[x as usize], &p);
    }
}

impl RowVisitor for ImageRow<'_> {
    #[inline]
    fn edge(&mut self, x: i32, c: f32) {
        self.put(x, c);
    }
    fn span(&mut self, a: i32, b: i32, c: f32) {
        for x in a..b {
            self.put(x, c);
        }
    }
}

/// `source` (texel space) scaled into `bounds`, bilinear, cut to the rounded corners.
#[allow(clippy::too_many_arguments)]
fn draw_image(
    cx: &mut Context,
    bounds: &Rect,
    corner_radii: &Corners,
    tex: &Texture,
    source: &Rect,
    opacity: f32,
    grayscale: bool,
    clip: &IRect,
) -> usize {
    if bounds.is_empty() || source.is_empty() || tex.x0 >= tex.x1 || tex.y0 >= tex.y1 {
        return 0;
    }
    let alpha = clamp01(opacity);
    if !(alpha > 0.0) {
        return 0;
    }
    let region = pixels_covering(bounds, clip);
    if region.is_empty() {
        return 0;
    }
    let radii = clamp_radii(corner_radii, bounds.size);
    let shape = RoundedRect::of(&limit_to(bounds, &cx.full, radii.max() + 2.0), radii);
    let du = source.width() / bounds.width();
    let dv = source.height() / bounds.height();

    let nx = (region.x1 - region.x0) as usize;
    let mut taps = std::mem::take(&mut cx.scratch.taps);
    taps.clear();
    taps.extend((0..nx).map(|i| {
        tap_at(
            source.left() + ((region.x0 + i as i32) as f32 + 0.5 - bounds.left()) * du,
            tex.x0,
            tex.x1,
        )
    }));

    for y in region.y0..region.y1 {
        let py = y as f32 + 0.5;
        let s = shape.row(py);
        if !(s.plateau > 0.0) {
            continue;
        }
        let v = tap_at(source.top() + (py - bounds.top()) * dv, tex.y0, tex.y1);
        let mut row = ImageRow {
            row: cx.target.row(y),
            r0: &tex.data[v.i0 as usize * tex.stride..],
            r1: &tex.data[v.i1 as usize * tex.stride..],
            taps: &taps,
            x0: region.x0,
            fv: v.f,
            alpha,
            grayscale,
        };
        walk_row(&s, region.x0, region.x1, &mut row);
    }
    cx.scratch.taps = taps;
    region.area()
}

fn draw_color_sprite(cx: &mut Context, s: &ColorSprite, clip: &IRect) -> usize {
    let tile = &s.tile;
    if tile.is_empty() || tile.page as usize >= cx.atlas.pages().len() {
        return 0;
    }
    let atlas = cx.atlas;
    let page = &atlas.pages()[tile.page as usize];
    if page.kind != AtlasKind::Color {
        return 0;
    }
    let texels = tile_texels(tile, page.width, page.height);
    let tex = Texture {
        data: &page.pixels,
        stride: page.width as usize * 4,
        x0: texels.x0,
        y0: texels.y0,
        x1: texels.x1,
        y1: texels.y1,
    };
    let source = Rect::from_xywh(
        tile.x as f32,
        tile.y as f32,
        tile.width as f32,
        tile.height as f32,
    );
    draw_image(
        cx,
        &s.bounds,
        &Corners::default(),
        &tex,
        &source,
        s.opacity,
        s.grayscale,
        clip,
    )
}

fn draw_picture(cx: &mut Context, p: &Picture, clip: &IRect) -> usize {
    let Some(image) = p.image.as_deref() else {
        return 0;
    };
    if image.width <= 0
        || image.height <= 0
        || image.pixels.len() < image.width as usize * image.height as usize
    {
        return 0;
    }
    let whole = Rect::from_xywh(0.0, 0.0, image.width as f32, image.height as f32);
    let source = if p.source.is_empty() { whole } else { p.source };
    let tex = Texture {
        data: bytemuck::cast_slice(&image.pixels),
        stride: image.width as usize * 4,
        x0: floor_in(source.left(), 0, image.width),
        y0: floor_in(source.top(), 0, image.height),
        x1: ceil_in(source.right(), 0, image.width),
        y1: ceil_in(source.bottom(), 0, image.height),
    };
    draw_image(
        cx,
        &p.bounds,
        &p.corner_radii,
        &tex,
        &source,
        p.opacity,
        p.grayscale,
        clip,
    )
}

// ---- Paths --------------------------------------------------------------------------------------

/// The path's contours into `raster`, in the region's own coordinates; contour ends clamped, the
/// points after the last end one more contour.
fn rasterize_contours(raster: &mut CoverageRasterizer, p: &PathPrimitive, region: &IRect) {
    raster.reset(region.x1 - region.x0, region.y1 - region.y0);
    raster.set_fill_rule(p.fill_rule);
    const FAR: f32 = 1e7;
    let ox = region.x0 as f32;
    let oy = region.y0 as f32;
    let local = |q: &atrament_base::Point| {
        atrament_base::pt(
            atrament_base::fclamp(q.x - ox, -FAR, FAR),
            atrament_base::fclamp(q.y - oy, -FAR, FAR),
        )
    };
    let n = p.points.len();
    let mut start = 0usize;
    let contour = |raster: &mut CoverageRasterizer, end: usize, start: &mut usize| {
        if end >= *start + 2 {
            raster.move_to(local(&p.points[*start]));
            for q in &p.points[*start + 1..end] {
                raster.line_to(local(q));
            }
            raster.close();
        }
        *start = end;
    };
    for &e in &p.contour_ends {
        let end = (e as usize).clamp(start, n);
        contour(raster, end, &mut start);
    }
    if start < n {
        contour(raster, n, &mut start);
    }
}

fn draw_path(cx: &mut Context, p: &PathPrimitive, clip: &IRect) -> usize {
    if p.points.len() < 3 {
        return 0;
    }
    let paint = paint_of(p.color);
    if !(paint.a > 0.0) {
        return 0;
    }
    let region = pixels_covering(&p.bounds, clip);
    if region.is_empty() {
        return 0;
    }
    if !p.points.iter().all(|q| q.x.is_finite() && q.y.is_finite()) {
        return 0;
    }
    let mut raster = std::mem::take(&mut cx.scratch.rasterizer);
    let mut cov = std::mem::take(&mut cx.scratch.coverage);
    rasterize_contours(&mut raster, p, &region);
    raster.accumulate(&mut cov);
    let w = (region.x1 - region.x0) as usize;
    for y in region.y0..region.y1 {
        let from = (y - region.y0) as usize * w;
        let row = &mut cx.target.row(y)[region.x0 as usize..region.x1 as usize];
        blend_alpha(row, &paint, &cov[from..from + w]);
    }
    cx.scratch.rasterizer = raster;
    cx.scratch.coverage = cov;
    region.area()
}

// ---- Underlines ---------------------------------------------------------------------------------

fn draw_underline(cx: &mut Context, u: &Underline, clip: &IRect) -> usize {
    if u.bounds.is_empty() {
        return 0;
    }
    let height = u.bounds.height();
    let thickness = if u.thickness > 0.0 {
        fmin(u.thickness, height)
    } else {
        0.0
    };
    if !(thickness > 0.0) {
        return 0;
    }
    if !u.wavy {
        let line = Quad {
            bounds: Rect::from_ltrb(
                u.bounds.left(),
                u.bounds.bottom() - thickness,
                u.bounds.right(),
                u.bounds.bottom(),
            ),
            background: Background::solid(u.color),
            ..Default::default()
        };
        return draw_quad(cx, &line, clip);
    }
    let paint = paint_of(u.color);
    if !(paint.a > 0.0) {
        return 0;
    }
    let region = pixels_covering(&u.bounds, clip);
    if region.is_empty() {
        return 0;
    }
    // A sine around the bounds' middle line whose stroke just fills their height, period 4 ×
    // thickness; the distance to it is |Δy| / √(1 + slope²), anti-aliased over a pixel.
    let amplitude = (height - thickness) / 2.0;
    let middle = u.bounds.top() + height / 2.0;
    let period = fmax(4.0 * thickness, 2.0);
    let omega = 2.0 * std::f32::consts::PI / period;
    let half_stroke = thickness / 2.0 + 0.5;
    let nx = (region.x1 - region.x0) as usize;
    let mut centre = std::mem::take(&mut cx.scratch.columns);
    let mut scales = std::mem::take(&mut cx.scratch.columns2);
    let mut horizontal = std::mem::take(&mut cx.scratch.columns3);
    let mut alpha = std::mem::take(&mut cx.scratch.alpha);
    centre.resize(nx, 0.0);
    scales.resize(nx, 0.0);
    horizontal.resize(nx, 0.0);
    alpha.resize(nx, 0.0);
    for i in 0..nx {
        let x = (region.x0 + i as i32) as f32;
        let phase = omega * (x + 0.5 - u.bounds.left());
        let slope = amplitude * omega * phase.cos();
        centre[i] = middle + amplitude * phase.sin();
        scales[i] = 1.0 / (1.0 + slope * slope).sqrt();
        // The part of the pixel inside the bounds' x span: crisp ends at fractional positions.
        horizontal[i] = clamp01(fmin(x + 1.0, u.bounds.right()) - fmax(x, u.bounds.left()));
    }
    for y in region.y0..region.y1 {
        let py = y as f32 + 0.5;
        for i in 0..nx {
            alpha[i] = clamp01(half_stroke - (py - centre[i]).abs() * scales[i]) * horizontal[i];
        }
        let row = &mut cx.target.row(y)[region.x0 as usize..region.x1 as usize];
        blend_alpha(row, &paint, &alpha);
    }
    cx.scratch.columns = centre;
    cx.scratch.columns2 = scales;
    cx.scratch.columns3 = horizontal;
    cx.scratch.alpha = alpha;
    region.area()
}

fn draw(cx: &mut Context, p: &Primitive, clip: &IRect) -> usize {
    match p {
        Primitive::Quad(q) => draw_quad(cx, q, clip),
        Primitive::Shadow(s) => draw_shadow(cx, s, clip),
        Primitive::MonochromeSprite(s) => draw_mono(cx, s, clip),
        Primitive::ColorSprite(s) => draw_color_sprite(cx, s, clip),
        Primitive::Picture(p) => draw_picture(cx, p, clip),
        Primitive::Path(p) => draw_path(cx, p, clip),
        Primitive::Underline(u) => draw_underline(cx, u, clip),
    }
}

// ---- Occlusion ----------------------------------------------------------------------------------

/// The pixels a primitive's drawing may touch (sprites are drawn at their rounded origin, the
/// tile's size).
fn drawn_bounds(p: &Primitive) -> Rect {
    if let Primitive::MonochromeSprite(sprite) = p {
        let (Some(x), Some(y)) = (
            pixel_origin(sprite.bounds.left()),
            pixel_origin(sprite.bounds.top()),
        ) else {
            return Rect::default();
        };
        return Rect::from_xywh(
            x as f32,
            y as f32,
            sprite.tile.width as f32,
            sprite.tile.height as f32,
        );
    }
    p.bounds()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cover {
    None,
    Partly,
    Fully,
}

/// Tiles of the target that a quad paints fully opaque: whatever is drawn there before that quad
/// is never seen, so it is not drawn (nor cleared). No byte changes.
struct Occlusion {
    clip: IRect,
    cols: i32,
    rows: i32,
    latest: Vec<u32>,
    any: bool,
}

const TILE: i32 = 16;

impl Occlusion {
    fn new(primitives: &[Primitive], clip: IRect) -> Self {
        let cols = (clip.x1 - clip.x0 + TILE - 1) / TILE;
        let rows = (clip.y1 - clip.y0 + TILE - 1) / TILE;
        let mut o = Occlusion {
            clip,
            cols,
            rows,
            latest: vec![0; cols as usize * rows as usize],
            any: false,
        };
        for (i, p) in primitives.iter().enumerate() {
            if let Primitive::Quad(q) = p {
                o.mark(q, i as u32 + 1);
            }
        }
        o
    }

    fn is_empty(&self) -> bool {
        !self.any
    }

    /// 1 + the index of the last primitive painting tile (tx, ty) opaque, 0 for none.
    #[inline]
    fn latest(&self, tx: i32, ty: i32) -> u32 {
        self.latest[ty as usize * self.cols as usize + tx as usize]
    }

    /// The pixels of tile row ty.
    fn band(&self, ty: i32) -> IRect {
        IRect::new(
            self.clip.x0,
            self.clip.y0 + ty * TILE,
            self.clip.x1,
            self.clip.y1.min(self.clip.y0 + (ty + 1) * TILE),
        )
    }

    fn tiles_of(&self, r: &IRect) -> (i32, i32, i32, i32) {
        (
            (r.x0 - self.clip.x0) / TILE,
            (r.x1 - 1 - self.clip.x0) / TILE + 1,
            (r.y0 - self.clip.y0) / TILE,
            (r.y1 - 1 - self.clip.y0) / TILE + 1,
        )
    }

    /// How much of `r` primitive `me` (1 + index) draws under a later opaque quad.
    fn cover(&self, r: &IRect, me: u32) -> Cover {
        let (tx0, tx1, ty0, ty1) = self.tiles_of(r);
        let mut hidden = false;
        let mut shown = false;
        for ty in ty0..ty1 {
            for tx in tx0..tx1 {
                if self.latest(tx, ty) > me {
                    hidden = true;
                } else {
                    shown = true;
                }
            }
            if hidden && shown {
                return Cover::Partly;
            }
        }
        if hidden { Cover::Fully } else { Cover::None }
    }

    fn for_each_visible_band(&self, r: &IRect, me: u32, mut f: impl FnMut(&IRect)) {
        let (tx0, tx1, ty0, ty1) = self.tiles_of(r);
        for ty in ty0..ty1 {
            let mut a = tx0;
            while a < tx1 && self.latest(a, ty) > me {
                a += 1;
            }
            if a == tx1 {
                continue;
            }
            let mut b = tx1 - 1;
            while self.latest(b, ty) > me {
                b -= 1;
            }
            let b0 = self.band(ty);
            let part = IRect::new(
                self.clip.x0 + a * TILE,
                b0.y0,
                self.clip.x0 + (b + 1) * TILE,
                b0.y1,
            )
            .intersected(r);
            if !part.is_empty() {
                f(&part);
            }
        }
    }

    /// A quad with an opaque fill paints every pixel it covers fully as opaque: the cross of its
    /// straight parts.
    fn mark(&mut self, q: &Quad, me: u32) {
        if q.bounds.is_empty() {
            return;
        }
        let opaque = q.background.color.a >= 1.0
            && (q.background.kind == BackgroundKind::Solid || q.background.color2.a >= 1.0);
        if !opaque {
            return;
        }
        let visible = pixels_covering(&q.mask.bounds, &self.clip);
        if visible.is_empty() {
            return;
        }
        let r = fmax(0.5, clamp_radii(&q.corner_radii, q.bounds.size).max());
        let (l, t, rt, b) = (
            q.bounds.left(),
            q.bounds.top(),
            q.bounds.right(),
            q.bounds.bottom(),
        );
        let inner = |x0: f32, y0: f32, x1: f32, y1: f32| {
            // Whole pixels whose centres lie at least half a pixel inside.
            IRect::new(
                ceil_in(x0, visible.x0, visible.x1),
                ceil_in(y0, visible.y0, visible.y1),
                floor_in(x1, visible.x0, visible.x1),
                floor_in(y1, visible.y0, visible.y1),
            )
        };
        self.fill(&inner(l, t + r - 0.5, rt, b - r + 0.5), me);
        self.fill(&inner(l + r - 0.5, t, rt - r + 0.5, b), me);
    }

    /// Tiles fully inside `r`.
    fn fill(&mut self, r: &IRect, me: u32) {
        if r.is_empty() {
            return;
        }
        let ox = r.x0 - self.clip.x0;
        let oy = r.y0 - self.clip.y0;
        let tx0 = (ox + TILE - 1) / TILE;
        let ty0 = (oy + TILE - 1) / TILE;
        // A tile at the clip's right or bottom edge is smaller: it counts when r reaches that edge.
        let ex = r.x1 - self.clip.x0;
        let ey = r.y1 - self.clip.y0;
        let tx1 = if r.x1 == self.clip.x1 {
            self.cols
        } else {
            ex / TILE
        };
        let ty1 = if r.y1 == self.clip.y1 {
            self.rows
        } else {
            ey / TILE
        };
        for ty in ty0..ty1 {
            for tx in tx0..tx1 {
                self.latest[ty as usize * self.cols as usize + tx as usize] = me;
                self.any = true;
            }
        }
    }
}

/// Source-over of a premultiplied colour with coverage onto a pixel (exposed for tests).
pub fn blend_over(dst: Pixel, src: PremulColor, coverage: f32) -> Pixel {
    unpack(over_packed(
        pack(dst),
        scale(packed(&paint_of_premul(src)), coverage8(clamp01(coverage))),
    ))
}

#[derive(Debug, Default)]
pub struct RasterRenderer;

impl RasterRenderer {
    pub fn new() -> Self {
        RasterRenderer
    }

    /// Clears `damage` (default: the whole target) to `clear`, then draws every primitive that
    /// meets it, in order.
    pub fn render(
        &mut self,
        scene: &Scene,
        atlas: &Atlas,
        target: &mut RasterView,
        clear: Color,
        damage: Option<Rect>,
    ) -> RasterStats {
        let mut stats = RasterStats::default();
        if !target.is_valid() {
            return stats;
        }
        let full = IRect::new(0, 0, target.width, target.height);
        let clip = match damage {
            Some(d) => pixels_covering(&d, &full),
            None => full,
        };
        if clip.is_empty() {
            return stats;
        }
        let mut cx = Context {
            target,
            atlas,
            full,
            scratch: Scratch::default(),
        };
        let primitives = scene.primitives();
        let occlusion = Occlusion::new(primitives, clip);

        // The clear, but for tiles an opaque quad paints over anyway.
        let background = solid(&paint_of(clear));
        for ty in 0..occlusion.rows {
            let band = occlusion.band(ty);
            let mut tx = 0;
            while tx < occlusion.cols {
                if occlusion.latest(tx, ty) != 0 {
                    tx += 1;
                    continue;
                }
                let mut end = tx + 1;
                while end < occlusion.cols && occlusion.latest(end, ty) == 0 {
                    end += 1;
                }
                let x0 = band.x0 + tx * TILE;
                let x1 = band.x1.min(band.x0 + end * TILE);
                for y in band.y0..band.y1 {
                    cx.target.row(y)[x0 as usize..x1 as usize].fill(background);
                }
                tx = end;
            }
        }

        for (i, primitive) in primitives.iter().enumerate() {
            let visible = pixels_covering(&primitive.mask().bounds, &clip);
            if visible.is_empty() {
                continue;
            }
            let me = i as u32 + 1;
            let mut touched = 0usize;
            let mut cover = Cover::None;
            let mut reach = IRect::default();
            if !occlusion.is_empty() {
                reach = pixels_covering(&drawn_bounds(primitive), &visible);
                if reach.is_empty() {
                    continue;
                }
                cover = occlusion.cover(&reach, me);
            }
            match cover {
                Cover::None => touched = draw(&mut cx, primitive, &visible),
                Cover::Partly => {
                    // Band by band of tiles, from the first to the last tile not painted over
                    // later.
                    occlusion.for_each_visible_band(&reach, me, |part| {
                        touched += draw(&mut cx, primitive, part);
                    });
                }
                Cover::Fully => {}
            }
            if touched > 0 {
                stats.primitives += 1;
                stats.pixels_touched += touched;
            }
        }
        stats
    }

    /// The same into pixels it owns.
    pub fn render_target(
        &mut self,
        scene: &Scene,
        atlas: &Atlas,
        target: &mut RasterTarget,
        clear: Color,
        damage: Option<Rect>,
    ) -> RasterStats {
        self.render(scene, atlas, &mut target.view(), clear, damage)
    }
}
