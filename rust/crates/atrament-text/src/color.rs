//! Colour glyphs (colour emoji): a `COLR` glyph — version 0's layers of solid-filled outlines,
//! version 1's paint graph of transforms, clips, gradients and composites — painted through
//! read-fonts' `PaintSink` onto a premultiplied RGBA canvas with the coverage rasterizer, and a
//! `CBDT` or `sbix` bitmap (PNG) decoded and scaled to the size. The text system puts the result
//! into the atlas's Color pages (`AtlasKind::Color`), drawn as colour sprites by both renderers.
//!
//! Palette 0 gives the colours; the foreground colour (palette index 0xFFFF) is the text's colour:
//! a glyph painted with it says so (`ColorBitmap::uses_foreground`), and the text system keys its
//! tile by the colour too — a glyph that does not use it keeps one tile for every text.

use atrament_base::{CoverageRasterizer, Point};
use read_fonts::model::Font;
use read_fonts::model::glyph::bitmap::{Origin, Pixels};
use read_fonts::model::glyph::color::{Brush, ColorStop, CompositeMode, Extend, PaintSink};
use read_fonts::model::glyph::outline::{DrawMemory, DrawOptions, PathSink};
use read_fonts::types::{BoundingBox, GlyphId, Matrix};

use crate::fonts::{FaceId, FontCollection};

/// A colour glyph's bitmap: premultiplied RGBA8, `left`/`top` relative to the pen (whole device
/// pixels, top negative above the baseline).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColorBitmap {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    pub rgba: Vec<u8>,
    /// Whether it was painted with the foreground colour (palette index 0xFFFF): its pixels are
    /// the text's colour's, not the glyph's alone.
    pub uses_foreground: bool,
}

/// Whether the face has colour glyphs at all (a `COLR` table, or colour bitmaps).
pub fn has_color_glyphs(font: &Font) -> bool {
    !font.color_glyphs().is_empty() || !font.bitmap_strikes().is_empty()
}

/// The colour bitmap of `glyph` at `size` device pixels (the pen's x fraction `subpixel`); none
/// for a glyph with no colour version (drawn from its outline as any glyph).
pub fn rasterize_color_glyph(
    fonts: &FontCollection,
    face: FaceId,
    glyph: u32,
    size: f32,
    subpixel: f32,
    foreground: [f32; 4],
) -> Option<ColorBitmap> {
    let font = fonts.font(face)?;
    if !(size > 0.0) || !size.is_finite() || size > 2048.0 {
        return None;
    }
    let gid = GlyphId::new(glyph);
    if let Some(cg) = font.color_glyphs().get(gid) {
        return paint_colr(
            font,
            &cg,
            size,
            subpixel,
            fonts.units_per_em(face).max(1) as f32,
            foreground,
        );
    }
    let strikes = font.bitmap_strikes();
    if strikes.is_empty() {
        return None;
    }
    let bitmap = strikes.select_bitmap(gid, Some(size))?;
    let Pixels::Png(data) = bitmap.pixels() else {
        return None; // (uncompressed and mask bitmaps: none of Brulion's fonts has them)
    };
    let (w, h, rgba) = decode_png(data)?;
    let ppem = bitmap.ppem() as f32;
    if !(ppem > 0.0) {
        return None;
    }
    let f = size / ppem;
    let width = ((w as f32 * f).round() as i32).max(1);
    let height = ((h as f32 * f).round() as i32).max(1);
    // The outer bearings in font units, the inner ones (the corner's) in the strike's pixels.
    let units = size / fonts.units_per_em(face).max(1) as f32;
    let x = bitmap.x_bearing() as f32 * units + bitmap.inner_x_bearing() as f32 * f;
    let y_up = bitmap.y_bearing() as f32 * units + bitmap.inner_y_bearing() as f32 * f;
    let left = (x + subpixel).round() as i32;
    let top = match bitmap.origin() {
        Origin::TopLeft => -y_up.round() as i32,
        Origin::BottomLeft => -(y_up + h as f32 * f).round() as i32,
    };
    Some(ColorBitmap {
        left,
        top,
        width,
        height,
        rgba: resample(&rgba, w as i32, h as i32, width, height),
        uses_foreground: false,
    })
}

/// A PNG as premultiplied RGBA8.
fn decode_png(data: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width, info.height);
    let px: Vec<[u8; 4]> = match info.color_type {
        png::ColorType::Rgba => buf.chunks(4).map(|p| [p[0], p[1], p[2], p[3]]).collect(),
        png::ColorType::Rgb => buf.chunks(3).map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => buf.chunks(2).map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Grayscale => buf.iter().map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return None,
    };
    let mut out = Vec::with_capacity(px.len() * 4);
    for [r, g, b, a] in px.into_iter().take((w * h) as usize) {
        let m = |c: u8| ((c as u32 * a as u32 + 127) / 255) as u8;
        out.extend([m(r), m(g), m(b), a]);
    }
    Some((w, h, out))
}

/// Bilinear resampling of premultiplied RGBA (a box filter's average when shrinking much).
fn resample(src: &[u8], sw: i32, sh: i32, dw: i32, dh: i32) -> Vec<u8> {
    let mut out = vec![0u8; (dw * dh * 4) as usize];
    let fx = sw as f32 / dw as f32;
    let fy = sh as f32 / dh as f32;
    let at = |x: i32, y: i32, c: usize| {
        src[((y.clamp(0, sh - 1) * sw + x.clamp(0, sw - 1)) * 4) as usize + c] as f32
    };
    for y in 0..dh {
        for x in 0..dw {
            // The source area this pixel covers, sampled on a grid (enough for emoji's scale).
            let samples = (fx.max(fy).ceil() as i32).clamp(1, 8);
            let mut acc = [0f32; 4];
            for sy in 0..samples {
                for sx in 0..samples {
                    let u = (x as f32 + (sx as f32 + 0.5) / samples as f32) * fx - 0.5;
                    let v = (y as f32 + (sy as f32 + 0.5) / samples as f32) * fy - 0.5;
                    let (x0, y0) = (u.floor() as i32, v.floor() as i32);
                    let (tx, ty) = (u - x0 as f32, v - y0 as f32);
                    for (c, a) in acc.iter_mut().enumerate() {
                        let top = at(x0, y0, c) * (1.0 - tx) + at(x0 + 1, y0, c) * tx;
                        let bottom = at(x0, y0 + 1, c) * (1.0 - tx) + at(x0 + 1, y0 + 1, c) * tx;
                        *a += top * (1.0 - ty) + bottom * ty;
                    }
                }
            }
            let n = (samples * samples) as f32;
            let i = ((y * dw + x) * 4) as usize;
            for c in 0..4 {
                out[i + c] = (acc[c] / n).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

/// x' = a·x + c·y + e, y' = b·x + d·y + f.
#[derive(Clone, Copy, Debug)]
struct Affine([f32; 6]);

impl Affine {
    fn then(self, m: Affine) -> Affine {
        // self ∘ m: m applied first.
        let [a, b, c, d, e, f] = self.0;
        let [a2, b2, c2, d2, e2, f2] = m.0;
        Affine([
            a * a2 + c * b2,
            b * a2 + d * b2,
            a * c2 + c * d2,
            b * c2 + d * d2,
            a * e2 + c * f2 + e,
            b * e2 + d * f2 + f,
        ])
    }
    fn apply(&self, p: Point) -> Point {
        let [a, b, c, d, e, f] = self.0;
        Point {
            x: a * p.x + c * p.y + e,
            y: b * p.x + d * p.y + f,
        }
    }
    fn inverse(&self) -> Option<Affine> {
        let [a, b, c, d, e, f] = self.0;
        let det = a * d - b * c;
        if det.abs() < 1e-12 {
            return None;
        }
        let (ia, ib, ic, id) = (d / det, -b / det, -c / det, a / det);
        Some(Affine([
            ia,
            ib,
            ic,
            id,
            -(ia * e + ic * f),
            -(ib * e + id * f),
        ]))
    }
}

fn matrix(m: Matrix<f32>) -> Affine {
    Affine([m.xx, m.yx, m.xy, m.yy, m.dx, m.dy])
}

/// An outline under a transform into the rasterizer.
struct ToRaster<'r> {
    raster: &'r mut CoverageRasterizer,
    t: Affine,
}

impl PathSink for ToRaster<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.raster.move_to(self.t.apply(Point { x, y }));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.raster.line_to(self.t.apply(Point { x, y }));
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.raster.quad_to(
            self.t.apply(Point { x: cx, y: cy }),
            self.t.apply(Point { x, y }),
        );
    }
    fn curve_to(&mut self, c0x: f32, c0y: f32, c1x: f32, c1y: f32, x: f32, y: f32) {
        self.raster.cubic_to(
            self.t.apply(Point { x: c0x, y: c0y }),
            self.t.apply(Point { x: c1x, y: c1y }),
            self.t.apply(Point { x, y }),
        );
    }
    fn close(&mut self) {
        self.raster.close();
    }
}

struct Canvas<'f> {
    font: &'f Font,
    w: i32,
    h: i32,
    transforms: Vec<Affine>,
    clips: Vec<Vec<f32>>,
    /// Premultiplied RGBA in 0–1, and the mode the layer goes down with.
    layers: Vec<(Vec<[f32; 4]>, CompositeMode)>,
    palette: Vec<[f32; 4]>,
    /// The text's colour (straight RGBA 0–1), for palette index 0xFFFF.
    foreground: [f32; 4],
    used_foreground: std::cell::Cell<bool>,
}

impl Canvas<'_> {
    fn ctm(&self) -> Affine {
        *self.transforms.last().expect("the base transform")
    }
    fn mask(&self, draw: impl FnOnce(&mut CoverageRasterizer, Affine)) -> Vec<f32> {
        let mut raster = CoverageRasterizer::new();
        raster.reset(self.w, self.h);
        draw(&mut raster, self.ctm());
        raster.close();
        let mut bytes = vec![0u8; (self.w * self.h) as usize];
        raster.accumulate_bytes(&mut bytes, self.w as usize);
        let outer = self.clips.last();
        bytes
            .iter()
            .enumerate()
            .map(|(i, &c)| c as f32 / 255.0 * outer.map_or(1.0, |m| m[i]))
            .collect()
    }
    fn color(&self, index: u16, alpha: f32) -> [f32; 4] {
        let base = if index == 0xffff {
            self.used_foreground.set(true);
            self.foreground
        } else {
            self.palette
                .get(index as usize)
                .copied()
                .unwrap_or([0.0, 0.0, 0.0, 1.0])
        };
        let a = base[3] * alpha;
        [base[0] * a, base[1] * a, base[2] * a, a]
    }
    fn color_line(&self, stops: &[ColorStop], extend: Extend, t: f32) -> [f32; 4] {
        if stops.is_empty() {
            return [0.0; 4];
        }
        let t = match extend {
            Extend::Repeat => t - t.floor(),
            Extend::Reflect => {
                let m = t.rem_euclid(2.0);
                if m > 1.0 { 2.0 - m } else { m }
            }
            _ => t.clamp(0.0, 1.0),
        };
        let first = &stops[0];
        if t <= first.offset {
            return self.color(first.palette_index, first.alpha);
        }
        for w in stops.windows(2) {
            if t <= w[1].offset {
                let span = (w[1].offset - w[0].offset).max(1e-6);
                let k = (t - w[0].offset) / span;
                let (p, q) = (
                    self.color(w[0].palette_index, w[0].alpha),
                    self.color(w[1].palette_index, w[1].alpha),
                );
                return std::array::from_fn(|c| p[c] + (q[c] - p[c]) * k);
            }
        }
        let last = stops.last().expect("not empty");
        self.color(last.palette_index, last.alpha)
    }
    fn brush_at(&self, brush: &Brush, p: Point) -> [f32; 4] {
        match brush {
            Brush::Solid {
                palette_index,
                alpha,
            } => self.color(*palette_index, *alpha),
            Brush::LinearGradient {
                p0,
                p1,
                color_stops,
                extend,
            } => {
                let (dx, dy) = (p1.x - p0.x, p1.y - p0.y);
                let len = dx * dx + dy * dy;
                let t = if len > 0.0 {
                    ((p.x - p0.x) * dx + (p.y - p0.y) * dy) / len
                } else {
                    0.0
                };
                self.color_line(color_stops, *extend, t)
            }
            Brush::RadialGradient {
                c0,
                r0,
                c1,
                r1,
                color_stops,
                extend,
            } => {
                // The largest t whose circle passes through p with a radius not below zero.
                let (cdx, cdy, dr) = (c1.x - c0.x, c1.y - c0.y, r1 - r0);
                let (pdx, pdy) = (p.x - c0.x, p.y - c0.y);
                let a = cdx * cdx + cdy * cdy - dr * dr;
                let b = -2.0 * (pdx * cdx + pdy * cdy + r0 * dr);
                let c = pdx * pdx + pdy * pdy - r0 * r0;
                let ok = |t: f32| r0 + t * dr >= 0.0;
                let t = if a.abs() < 1e-6 {
                    if b.abs() < 1e-6 {
                        None
                    } else {
                        Some(-c / b).filter(|&t| ok(t))
                    }
                } else {
                    let disc = b * b - 4.0 * a * c;
                    if disc < 0.0 {
                        None
                    } else {
                        let s = disc.sqrt();
                        let (t1, t2) = ((-b + s) / (2.0 * a), (-b - s) / (2.0 * a));
                        let (hi, lo) = (t1.max(t2), t1.min(t2));
                        if ok(hi) {
                            Some(hi)
                        } else if ok(lo) {
                            Some(lo)
                        } else {
                            None
                        }
                    }
                };
                t.map_or([0.0; 4], |t| self.color_line(color_stops, *extend, t))
            }
            Brush::SweepGradient {
                c0,
                start_angle,
                end_angle,
                color_stops,
                extend,
            } => {
                // Clockwise in degrees (font units are y up: clockwise is the negative angle).
                let angle = (-(p.y - c0.y).atan2(p.x - c0.x))
                    .to_degrees()
                    .rem_euclid(360.0);
                let span = end_angle - start_angle;
                let t = if span.abs() > 1e-6 {
                    (angle - start_angle) / span
                } else {
                    0.0
                };
                self.color_line(color_stops, *extend, t)
            }
        }
    }
}

impl PaintSink for Canvas<'_> {
    fn push_transform(&mut self, transform: Matrix<f32>) {
        let t = self.ctm().then(matrix(transform));
        self.transforms.push(t);
    }
    fn pop_transform(&mut self) {
        if self.transforms.len() > 1 {
            self.transforms.pop();
        }
    }
    fn push_clip_glyph(&mut self, glyph: GlyphId) {
        let font = self.font;
        let m = self.mask(|raster, t| {
            if let Some(g) = font.outline_glyphs().get(glyph) {
                let _ = g.draw(
                    &DrawOptions::new(),
                    DrawMemory::Scratch,
                    &mut ToRaster { raster, t },
                );
            }
        });
        self.clips.push(m);
    }
    fn push_clip_box(&mut self, b: BoundingBox<f32>) {
        let m = self.mask(|raster, t| {
            let corners = [
                (b.x_min, b.y_min),
                (b.x_min, b.y_max),
                (b.x_max, b.y_max),
                (b.x_max, b.y_min),
            ];
            raster.move_to(t.apply(Point {
                x: corners[0].0,
                y: corners[0].1,
            }));
            for &(x, y) in &corners[1..] {
                raster.line_to(t.apply(Point { x, y }));
            }
            raster.close();
        });
        self.clips.push(m);
    }
    fn pop_clip(&mut self) {
        self.clips.pop();
    }
    fn fill(&mut self, brush: Brush<'_>) {
        let Some(inverse) = self.ctm().inverse() else {
            return;
        };
        let clip = self.clips.last().cloned();
        let w = self.w;
        let mut layer = std::mem::take(&mut self.layers.last_mut().expect("the base layer").0);
        for (i, px) in layer.iter_mut().enumerate() {
            let cover = clip.as_ref().map_or(1.0, |m| m[i]);
            if cover <= 0.0 {
                continue;
            }
            let (x, y) = ((i as i32 % w) as f32 + 0.5, (i as i32 / w) as f32 + 0.5);
            let c = self.brush_at(&brush, inverse.apply(Point { x, y }));
            let a = c[3] * cover;
            for k in 0..4 {
                px[k] = c[k] * cover + px[k] * (1.0 - a);
            }
        }
        self.layers.last_mut().expect("the base layer").0 = layer;
    }
    fn push_layer(&mut self, mode: CompositeMode) {
        self.layers
            .push((vec![[0.0; 4]; (self.w * self.h) as usize], mode));
    }
    fn pop_layer(&mut self) {
        if self.layers.len() < 2 {
            return;
        }
        let (src, mode) = self.layers.pop().expect("two layers");
        let dst = &mut self.layers.last_mut().expect("one layer").0;
        for (d, s) in dst.iter_mut().zip(&src) {
            *d = composite(mode, *s, *d);
        }
    }
}

/// `s` onto `d` (premultiplied) by `mode`: Porter-Duff's, plus, screen and multiply; others as
/// source over.
fn composite(mode: CompositeMode, s: [f32; 4], d: [f32; 4]) -> [f32; 4] {
    let (sa, da) = (s[3], d[3]);
    let pd = |fs: f32, fd: f32| -> [f32; 4] { std::array::from_fn(|k| s[k] * fs + d[k] * fd) };
    match mode {
        CompositeMode::Clear => [0.0; 4],
        CompositeMode::Src => s,
        CompositeMode::Dest => d,
        CompositeMode::DestOver => pd(1.0 - da, 1.0),
        CompositeMode::SrcIn => pd(da, 0.0),
        CompositeMode::DestIn => pd(0.0, sa),
        CompositeMode::SrcOut => pd(1.0 - da, 0.0),
        CompositeMode::DestOut => pd(0.0, 1.0 - sa),
        CompositeMode::SrcAtop => pd(da, 1.0 - sa),
        CompositeMode::DestAtop => pd(1.0 - da, sa),
        CompositeMode::Xor => pd(1.0 - da, 1.0 - sa),
        CompositeMode::Plus => std::array::from_fn(|k| (s[k] + d[k]).min(1.0)),
        CompositeMode::Screen => std::array::from_fn(|k| s[k] + d[k] - s[k] * d[k]),
        CompositeMode::Multiply => {
            std::array::from_fn(|k| s[k] * d[k] + s[k] * (1.0 - da) + d[k] * (1.0 - sa))
        }
        _ => pd(1.0, 1.0 - sa),
    }
}

fn paint_colr(
    font: &Font,
    glyph: &read_fonts::model::glyph::color::ColorGlyph,
    size: f32,
    subpixel: f32,
    upem: f32,
    foreground: [f32; 4],
) -> Option<ColorBitmap> {
    let e = glyph.extents().ok()?;
    let scale = size / upem;
    let left = (e.x_bearing * scale + subpixel).floor() as i32 - 1;
    let right = ((e.x_bearing + e.width) * scale + subpixel).ceil() as i32 + 1;
    let top = (-e.y_bearing * scale).floor() as i32 - 1;
    let bottom = (-(e.y_bearing - e.height) * scale).ceil() as i32 + 1;
    let (w, h) = (right - left, bottom - top);
    if w <= 0 || h <= 0 || w > 4096 || h > 4096 {
        return None;
    }
    let palette = font
        .palettes()
        .get(0)
        .map(|p| {
            p.colors()
                .iter()
                .map(|c| {
                    [
                        c.red as f32 / 255.0,
                        c.green as f32 / 255.0,
                        c.blue as f32 / 255.0,
                        c.alpha as f32 / 255.0,
                    ]
                })
                .collect()
        })
        .unwrap_or_default();
    let mut canvas = Canvas {
        font,
        w,
        h,
        transforms: vec![Affine([
            scale,
            0.0,
            0.0,
            -scale,
            subpixel - left as f32,
            -top as f32,
        ])],
        clips: Vec::new(),
        layers: vec![(vec![[0.0; 4]; (w * h) as usize], CompositeMode::SrcOver)],
        palette,
        foreground,
        used_foreground: std::cell::Cell::new(false),
    };
    glyph.paint(&mut canvas).ok()?;
    let layer = &canvas.layers[0].0;
    let rgba = layer
        .iter()
        .flat_map(|p| p.map(|c| (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8))
        .collect();
    Some(ColorBitmap {
        left,
        top,
        width: w,
        height: h,
        rgba,
        uses_foreground: canvas.used_foreground.get(),
    })
}
