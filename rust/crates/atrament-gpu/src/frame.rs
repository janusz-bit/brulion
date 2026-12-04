//! A scene as the GPU draws it (`gpu/gpuframe.cpp`, docs/ATRAMENT.md D5, D12): instances of five
//! shader kinds in painter's order, one batch per run of instances of the same kind and texture —
//! the shape of GPUI's renderers (one instanced draw per run of same-kind primitives).
//!
//! The CPU renderer (`atrament-raster`) is the reference: every value a shader needs is computed
//! here with the CPU renderer's arithmetic (`atrament_raster::pixelmath`: radii clamped, the inner
//! edge of a border, gradient lines, σ and the erf factors of a shadow, the wave of an underline),
//! so a fragment shader only evaluates the per-pixel formula. Content masks cut each instance's
//! rectangle in whole pixels, as the CPU renderer cuts each primitive.
//!
//! Kinds:
//!   Quad       quads, straight underlines, shadows without blur
//!   Shadow     blurred rounded rectangles
//!   Sprite     A8 coverage × a colour: monochrome glyphs, and paths (their coverage rasterized
//!              on the CPU into tiles of the builder's own path atlas, cached by content)
//!   Image      premultiplied RGBA, bilinear, cut to rounded corners: colour sprites and pictures
//!   Underline  wavy underlines

use std::sync::Arc;

use atrament_base::{
    Corners, CoverageRasterizer, Edges, HASH_SEED, Point, Rect, fmax, hash_combine, hash_float,
};
use atrament_raster::pixelmath::{
    IRect, Premul, ceil_in, clamp_radii, clamp_widths, clamp01, floor_in, gradient_line, limit_to,
    pixels_covering, premul, sprite_placement, tile_texels,
};
use atrament_scene::{
    Atlas, AtlasBitmap, AtlasKind, Background, BackgroundKind, ColorSprite, ImageData,
    MonochromeSprite, PathPrimitive, Picture, Primitive, Quad, Scene, Shadow, Underline,
};
use bytemuck::{Pod, Zeroable};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GpuKind {
    Quad,
    Shadow,
    Sprite,
    Image,
    Underline,
}

pub const GPU_KINDS: usize = 5;

/// How a kind's instances reach its shaders: the shaders' stem (`<name>Vertex`,
/// `<name>Fragment` in atrament.wgsl), their size, how many vec4 attributes they are (shader
/// locations 1…; 0 is the unit square's corner), whether the kind samples a texture.
#[derive(Clone, Copy, Debug)]
pub struct GpuKindLayout {
    pub name: &'static str,
    pub stride: u32,
    pub vec4s: u32,
    pub textured: bool,
}

impl GpuKind {
    pub const ALL: [GpuKind; GPU_KINDS] = [
        GpuKind::Quad,
        GpuKind::Shadow,
        GpuKind::Sprite,
        GpuKind::Image,
        GpuKind::Underline,
    ];

    pub fn layout(self) -> GpuKindLayout {
        let of = |name, stride: usize, textured| GpuKindLayout {
            name,
            stride: stride as u32,
            vec4s: (stride / 16) as u32,
            textured,
        };
        match self {
            GpuKind::Quad => of("quad", size_of::<GpuQuadInstance>(), false),
            GpuKind::Shadow => of("shadow", size_of::<GpuShadowInstance>(), false),
            GpuKind::Sprite => of("sprite", size_of::<GpuSpriteInstance>(), true),
            GpuKind::Image => of("image", size_of::<GpuImageInstance>(), true),
            GpuKind::Underline => of("underline", size_of::<GpuUnderlineInstance>(), false),
        }
    }
}

// Every instance starts with the pixels it draws, [x0, x1) × [y0, y1) in device pixels: its
// primitive's reach cut to its content mask (and the target).

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct GpuQuadInstance {
    pub rect: [f32; 4],
    /// The rounded rectangle: centre x, y, half width, half height.
    pub outer: [f32; 4],
    /// Top-left, top-right, bottom-right, bottom-left.
    pub outer_radii: [f32; 4],
    /// The border's inner edge (half width or height 0: none, all border).
    pub inner: [f32; 4],
    pub inner_radii: [f32; 4],
    /// Premultiplied, 0–1.
    pub fill: [f32; 4],
    /// A gradient's end.
    pub fill2: [f32; 4],
    /// Premultiplied; alpha 0: no border.
    pub border: [f32; 4],
    /// t = gx·x + gy·y + g0; [3] = 1 for a gradient.
    pub gradient: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct GpuShadowInstance {
    pub rect: [f32; 4],
    /// Centre x, y, half width, half height.
    pub r#box: [f32; 4],
    pub radii: [f32; 4],
    /// Premultiplied.
    pub color: [f32; 4],
    /// σ, √½ / σ, 1 / (√(2π) σ), 3σ.
    pub blur: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct GpuSpriteInstance {
    pub rect: [f32; 4],
    /// texel = pixel − shift (whole numbers); [2], [3] unused.
    pub shift: [f32; 4],
    /// Premultiplied.
    pub color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct GpuImageInstance {
    pub rect: [f32; 4],
    /// The rounded rectangle it is cut to: centre x, y, half width, half height.
    pub shape: [f32; 4],
    pub radii: [f32; 4],
    /// Bounds' left, top; texels per pixel along x, y.
    pub map: [f32; 4],
    /// The source rectangle's left, top; opacity; 1 = grey.
    pub source: [f32; 4],
    /// The texels that may be read: [x0, x1) × [y0, y1).
    pub limits: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct GpuUnderlineInstance {
    pub rect: [f32; 4],
    /// Left, right, middle line, amplitude.
    pub wave: [f32; 4],
    /// ω, half the stroke + half a pixel; [2], [3] unused.
    pub wave2: [f32; 4],
    /// Premultiplied.
    pub color: [f32; 4],
}

/// Which texture a batch samples.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GpuTexture {
    #[default]
    None,
    /// A page of the scene's atlas.
    Atlas(u32),
    /// A page of the builder's path atlas.
    PathAtlas(u32),
    /// A picture, by `ImageData::id`.
    Picture(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GpuBatch {
    pub kind: GpuKind,
    pub texture: GpuTexture,
    /// Bytes into `GpuFrame::instances`.
    pub offset: usize,
    pub count: u32,
}

#[derive(Clone, Debug, Default)]
pub struct GpuFrame {
    /// Device pixels.
    pub width: i32,
    pub height: i32,
    /// Every batch's instances, batch after batch.
    pub instances: Vec<u8>,
    pub batches: Vec<GpuBatch>,
    /// The pictures the batches show, kept alive while the frame is drawn.
    pub pictures: Vec<Arc<ImageData>>,
    /// Drawn: not cut away by masks, not transparent.
    pub primitives: usize,
}

/// Builds frames; keeps the path atlas (coverage tiles of paths) between them.
#[derive(Debug)]
pub struct GpuFrameBuilder {
    paths: Atlas,
    rasterizer: CoverageRasterizer,
    frames: u64,
    /// The batches' instance buffers of the last frame, cleared (their capacity kept).
    spare: Vec<Vec<u8>>,
}

impl Default for GpuFrameBuilder {
    fn default() -> Self {
        Self::new()
    }
}

// ---- The CPU renderer's arithmetic, so both draw the same pixels ------------------------------

/// Centre and half sizes of a rounded rectangle, as the CPU renderer's (zero for an empty one).
fn r#box(r: &Rect) -> [f32; 4] {
    if r.is_empty() {
        return [0.0; 4];
    }
    let hw = r.width() / 2.0;
    let hh = r.height() / 2.0;
    [r.left() + hw, r.top() + hh, hw, hh]
}

fn color4(p: &Premul) -> [f32; 4] {
    [p.r, p.g, p.b, p.a]
}

fn radii4(c: &Corners) -> [f32; 4] {
    [c.top_left, c.top_right, c.bottom_right, c.bottom_left]
}

fn rect4(r: &IRect) -> [f32; 4] {
    [r.x0 as f32, r.y0 as f32, r.x1 as f32, r.y1 as f32]
}

/// Below this blur a shadow is a sharp rounded rectangle.
const MIN_BLUR: f32 = 0.01;

/// The batches in painter's order, each with its instances and the pixels they reach, until
/// `finish()` lays them out in the frame.
struct Pending {
    batch: GpuBatch,
    bounds: IRect,
    bytes: Vec<u8>,
}

struct Writer<'a> {
    frame: &'a mut GpuFrame,
    pending: Vec<Pending>,
    atlas: &'a Atlas,
    paths: &'a mut Atlas,
    rasterizer: &'a mut CoverageRasterizer,
    spare: &'a mut Vec<Vec<u8>>,
    full: IRect,
}

fn overlaps(a: &IRect, b: &IRect) -> bool {
    a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1
}

/// A path's points relative to its tile's origin, far ones clamped (as the CPU renderer's).
#[derive(Clone, Copy)]
struct PathFrame {
    ox: f32,
    oy: f32,
}

impl PathFrame {
    fn local(&self, p: &Point) -> Point {
        const FAR: f32 = 1e7;
        Point {
            x: (p.x - self.ox).clamp(-FAR, FAR),
            y: (p.y - self.oy).clamp(-FAR, FAR),
        }
    }
}

/// Each contour's [begin, end) as the CPU renderer reads them (ends clamped, the rest one more
/// contour).
fn for_each_contour(p: &PathPrimitive, mut contour: impl FnMut(usize, usize)) {
    let n = p.points.len();
    let mut start = 0;
    for &e in &p.contour_ends {
        let end = (e as usize).clamp(start, n);
        contour(start, end);
        start = end;
    }
    if start < n {
        contour(start, n);
    }
}

/// The path atlas's key: the tile's size, the fill rule and every contour's local points.
fn path_key(p: &PathPrimitive, local: PathFrame, w: i32, h: i32) -> u64 {
    let mut key = hash_combine(
        hash_combine(hash_combine(HASH_SEED, w as u64), h as u64),
        p.fill_rule as u64,
    );
    for_each_contour(p, |begin, end| {
        key = hash_combine(key, (end - begin) as u64);
        for pt in &p.points[begin..end] {
            let l = local.local(pt);
            key = hash_float(l.y, hash_float(l.x, key));
        }
    });
    key
}

impl Writer<'_> {
    fn add(&mut self, p: &Primitive, visible: &IRect) {
        match p {
            Primitive::Quad(q) => self.quad(q, visible),
            Primitive::Shadow(s) => self.shadow(s, visible),
            Primitive::MonochromeSprite(s) => self.monochrome(s, visible),
            Primitive::ColorSprite(s) => self.color_sprite(s, visible),
            Primitive::Picture(pic) => self.picture(pic, visible),
            Primitive::Path(path) => self.path(path, visible),
            Primitive::Underline(u) => self.underline(u, visible),
        }
    }

    fn emit<T: Pod>(&mut self, kind: GpuKind, texture: GpuTexture, rect: [f32; 4], instance: &T) {
        const { assert!(size_of::<T>().is_multiple_of(16)) };
        let r = IRect::new(
            rect[0] as i32,
            rect[1] as i32,
            rect[2] as i32,
            rect[3] as i32,
        );
        let into = match self.joinable(kind, texture, &r) {
            Some(i) => i,
            None => {
                let mut bytes = self.spare.pop().unwrap_or_default();
                bytes.clear();
                self.pending.push(Pending {
                    batch: GpuBatch {
                        kind,
                        texture,
                        offset: 0,
                        count: 0,
                    },
                    bounds: r,
                    bytes,
                });
                self.pending.len() - 1
            }
        };
        let p = &mut self.pending[into];
        p.bounds = IRect::new(
            p.bounds.x0.min(r.x0),
            p.bounds.y0.min(r.y0),
            p.bounds.x1.max(r.x1),
            p.bounds.y1.max(r.y1),
        );
        p.bytes.extend_from_slice(bytemuck::bytes_of(instance));
        p.batch.count += 1;
        self.frame.primitives += 1;
    }

    /// The latest batch of this kind and texture that the pixels `r` may join: none of the
    /// batches drawn after it reaches them (painter's order only matters where pixels overlap).
    fn joinable(&self, kind: GpuKind, texture: GpuTexture, r: &IRect) -> Option<usize> {
        const LOOKBACK: usize = 64; // (the batches looked back over: a frame has a few dozen)
        for (i, p) in self.pending.iter().enumerate().rev().take(LOOKBACK) {
            if p.batch.kind == kind && p.batch.texture == texture {
                return Some(i);
            }
            if overlaps(&p.bounds, r) {
                return None;
            }
        }
        None
    }

    /// The batches into the frame: their instances one after another, each batch's at its offset.
    fn finish(&mut self) {
        let total: usize = self.pending.iter().map(|p| p.bytes.len()).sum();
        self.frame.instances.reserve(total);
        for mut p in self.pending.drain(..) {
            p.batch.offset = self.frame.instances.len();
            self.frame.instances.extend_from_slice(&p.bytes);
            self.frame.batches.push(p.batch);
            p.bytes.clear();
            self.spare.push(p.bytes);
        }
    }

    /// The quad's fill (a gradient's second colour and line) and border colour; false when none
    /// of them shows.
    fn quad_paint(g: &mut GpuQuadInstance, q: &Quad, widths: &Edges) -> bool {
        let fill = premul(q.background.color);
        let mut fill2 = fill;
        g.gradient = [0.0; 4];
        if q.background.kind == BackgroundKind::LinearGradient {
            fill2 = premul(q.background.color2);
            let line = gradient_line(&q.bounds, q.background.angle);
            g.gradient = [line.gx, line.gy, line.g0, 1.0];
        }
        let mut border = premul(q.border_color);
        let has_border = border.a > 0.0 && !widths.is_zero();
        if !has_border {
            border = Premul::default();
        }
        g.fill = color4(&fill);
        g.fill2 = color4(&fill2);
        g.border = color4(&border);
        has_border || fill.a > 0.0 || fill2.a > 0.0
    }

    /// The rounded box (limited to near the target) and, with a border, the box inside it.
    fn quad_shape(&self, g: &mut GpuQuadInstance, q: &Quad, widths: &Edges, has_border: bool) {
        let radii = clamp_radii(&q.corner_radii, q.bounds.size);
        let max_width = fmax(
            fmax(widths.top, widths.right),
            fmax(widths.bottom, widths.left),
        );
        let geometry = limit_to(&q.bounds, &self.full, radii.max() + max_width + 2.0);
        g.outer = r#box(&geometry);
        g.outer_radii = radii4(&radii);
        if !has_border {
            return;
        }
        let inner_rect = geometry.inset(widths);
        let inner_radii = clamp_radii(
            &Corners {
                top_left: radii.top_left - fmax(widths.top, widths.left),
                top_right: radii.top_right - fmax(widths.top, widths.right),
                bottom_right: radii.bottom_right - fmax(widths.bottom, widths.right),
                bottom_left: radii.bottom_left - fmax(widths.bottom, widths.left),
            },
            inner_rect.size,
        );
        g.inner = r#box(&inner_rect);
        g.inner_radii = radii4(&inner_radii);
    }

    fn quad(&mut self, q: &Quad, clip: &IRect) {
        if q.bounds.is_empty() {
            return;
        }
        let region = pixels_covering(&q.bounds, clip);
        if region.is_empty() {
            return;
        }
        let mut g = GpuQuadInstance::default();
        let widths = clamp_widths(&q.border_widths);
        if !Self::quad_paint(&mut g, q, &widths) {
            return;
        }
        g.rect = rect4(&region);
        let has_border = g.border[3] > 0.0;
        self.quad_shape(&mut g, q, &widths, has_border);
        self.emit(GpuKind::Quad, GpuTexture::None, g.rect, &g);
    }

    fn shadow(&mut self, s: &Shadow, clip: &IRect) {
        if s.bounds.is_empty() {
            return;
        }
        let color = premul(s.color);
        if !(color.a > 0.0) {
            return;
        }
        let radii = clamp_radii(&s.corner_radii, s.bounds.size);
        if !(s.blur_radius >= MIN_BLUR) {
            let sharp = Quad {
                bounds: s.bounds,
                background: Background::solid(s.color),
                corner_radii: radii,
                ..Default::default()
            };
            self.quad(&sharp, clip);
            return;
        }
        let sigma = s.blur_radius / 2.0;
        let reach = 3.0 * sigma;
        let region = pixels_covering(&s.bounds.dilated(reach), clip);
        if region.is_empty() {
            return;
        }
        let g = GpuShadowInstance {
            rect: rect4(&region),
            r#box: r#box(&limit_to(
                &s.bounds,
                &self.full,
                radii.max() + 6.0 * sigma + 2.0,
            )),
            radii: radii4(&radii),
            color: color4(&color),
            blur: [
                sigma,
                std::f32::consts::SQRT_2 / 2.0 / sigma,
                1.0 / ((2.0 * std::f32::consts::PI).sqrt() * sigma),
                reach,
            ],
        };
        self.emit(GpuKind::Shadow, GpuTexture::None, g.rect, &g);
    }

    /// Coverage texels at `shift` (texel = pixel − shift), tinted.
    fn sprite(&mut self, texture: GpuTexture, region: &IRect, sx: i64, sy: i64, color: &Premul) {
        let g = GpuSpriteInstance {
            rect: rect4(region),
            shift: [sx as f32, sy as f32, 0.0, 0.0],
            color: color4(color),
        };
        self.emit(GpuKind::Sprite, texture, g.rect, &g);
    }

    fn monochrome(&mut self, s: &MonochromeSprite, clip: &IRect) {
        let tile = &s.tile;
        let Some(page) = self.atlas.pages().get(tile.page as usize) else {
            return;
        };
        if tile.is_empty() || s.bounds.is_empty() || page.kind != AtlasKind::Alpha {
            return;
        }
        let color = premul(s.color);
        if !(color.a > 0.0) {
            return;
        }
        let Some(at) = sprite_placement(tile, page.width, page.height, &s.bounds, clip) else {
            return;
        };
        self.sprite(
            GpuTexture::Atlas(tile.page),
            &at.region,
            at.sx,
            at.sy,
            &color,
        );
    }

    /// `source` (texel space, within `limits`) scaled into `bounds`, cut to the rounded corners.
    #[allow(clippy::too_many_arguments)]
    fn image(
        &mut self,
        texture: GpuTexture,
        bounds: &Rect,
        corner_radii: &Corners,
        limits: &IRect,
        source: &Rect,
        opacity: f32,
        grayscale: bool,
        clip: &IRect,
    ) {
        if bounds.is_empty() || source.is_empty() || limits.is_empty() {
            return;
        }
        let alpha = clamp01(opacity);
        if !(alpha > 0.0) {
            return;
        }
        let region = pixels_covering(bounds, clip);
        if region.is_empty() {
            return;
        }
        let radii = clamp_radii(corner_radii, bounds.size);
        let g = GpuImageInstance {
            rect: rect4(&region),
            shape: r#box(&limit_to(bounds, &self.full, radii.max() + 2.0)),
            radii: radii4(&radii),
            map: [
                bounds.left(),
                bounds.top(),
                source.width() / bounds.width(),
                source.height() / bounds.height(),
            ],
            source: [
                source.left(),
                source.top(),
                alpha,
                if grayscale { 1.0 } else { 0.0 },
            ],
            limits: rect4(limits),
        };
        self.emit(GpuKind::Image, texture, g.rect, &g);
    }

    fn color_sprite(&mut self, s: &ColorSprite, clip: &IRect) {
        let tile = &s.tile;
        let Some(page) = self.atlas.pages().get(tile.page as usize) else {
            return;
        };
        if tile.is_empty() || page.kind != AtlasKind::Color {
            return;
        }
        let limits = tile_texels(tile, page.width, page.height);
        let source = Rect::from_xywh(
            tile.x as f32,
            tile.y as f32,
            tile.width as f32,
            tile.height as f32,
        );
        self.image(
            GpuTexture::Atlas(tile.page),
            &s.bounds,
            &Corners::default(),
            &limits,
            &source,
            s.opacity,
            s.grayscale,
            clip,
        );
    }

    fn picture(&mut self, p: &Picture, clip: &IRect) {
        let Some(data) = &p.image else {
            return;
        };
        if data.width <= 0
            || data.height <= 0
            || data.pixels.len() < data.width as usize * data.height as usize
        {
            return;
        }
        let whole = Rect::from_xywh(0.0, 0.0, data.width as f32, data.height as f32);
        let source = if p.source.is_empty() { whole } else { p.source };
        let limits = IRect::new(
            floor_in(source.left(), 0, data.width),
            floor_in(source.top(), 0, data.height),
            ceil_in(source.right(), 0, data.width),
            ceil_in(source.bottom(), 0, data.height),
        );
        let batches = self.pending.len();
        self.image(
            GpuTexture::Picture(data.id),
            &p.bounds,
            &p.corner_radii,
            &limits,
            &source,
            p.opacity,
            p.grayscale,
            clip,
        );
        if self.pending.len() != batches {
            self.frame.pictures.push(data.clone());
        }
    }

    /// The path's coverage in a w × h tile.
    fn rasterize_path(
        rasterizer: &mut CoverageRasterizer,
        p: &PathPrimitive,
        local: PathFrame,
        w: i32,
        h: i32,
    ) -> AtlasBitmap {
        rasterizer.reset(w, h);
        rasterizer.set_fill_rule(p.fill_rule);
        for_each_contour(p, |begin, end| {
            if end < begin + 2 {
                return;
            }
            rasterizer.move_to(local.local(&p.points[begin]));
            for pt in &p.points[begin + 1..end] {
                rasterizer.line_to(local.local(pt));
            }
            rasterizer.close();
        });
        let mut pixels = vec![0; w as usize * h as usize];
        rasterizer.accumulate_bytes(&mut pixels, w as usize);
        AtlasBitmap {
            width: w,
            height: h,
            bytes_per_pixel: 1,
            pixels,
        }
    }

    fn path(&mut self, p: &PathPrimitive, clip: &IRect) {
        if p.points.len() < 3 {
            return;
        }
        let color = premul(p.color);
        if !(color.a > 0.0) {
            return;
        }
        let region = pixels_covering(&p.bounds, clip);
        if region.is_empty()
            || !p
                .points
                .iter()
                .all(|pt| pt.x.is_finite() && pt.y.is_finite())
        {
            return;
        }
        // The coverage of the whole path within the target, whatever its mask: a tile shared by
        // every frame that draws the same path at the same subpixel offset.
        let tile_region = pixels_covering(&p.bounds, &self.full);
        let w = tile_region.x1 - tile_region.x0;
        let h = tile_region.y1 - tile_region.y0;
        let local = PathFrame {
            ox: tile_region.x0 as f32,
            oy: tile_region.y0 as f32,
        };
        let rasterizer = &mut *self.rasterizer;
        let tile = self
            .paths
            .get_or_insert(path_key(p, local, w, h), AtlasKind::Alpha, || {
                Some(Self::rasterize_path(rasterizer, p, local, w, h))
            });
        let Some(tile) = tile.filter(|t| !t.is_empty()) else {
            return;
        };
        self.sprite(
            GpuTexture::PathAtlas(tile.page),
            &region,
            tile_region.x0 as i64 - tile.x as i64,
            tile_region.y0 as i64 - tile.y as i64,
            &color,
        );
    }

    fn underline(&mut self, u: &Underline, clip: &IRect) {
        if u.bounds.is_empty() {
            return;
        }
        let height = u.bounds.height();
        let thickness = if u.thickness > 0.0 {
            u.thickness.min(height)
        } else {
            0.0
        };
        if !(thickness > 0.0) {
            return;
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
            self.quad(&line, clip);
            return;
        }
        let color = premul(u.color);
        if !(color.a > 0.0) {
            return;
        }
        let region = pixels_covering(&u.bounds, clip);
        if region.is_empty() {
            return;
        }
        let period = fmax(4.0 * thickness, 2.0);
        let g = GpuUnderlineInstance {
            rect: rect4(&region),
            wave: [
                u.bounds.left(),
                u.bounds.right(),
                u.bounds.top() + height / 2.0,
                (height - thickness) / 2.0,
            ],
            wave2: [
                2.0 * std::f32::consts::PI / period,
                thickness / 2.0 + 0.5,
                0.0,
                0.0,
            ],
            color: color4(&color),
        };
        self.emit(GpuKind::Underline, GpuTexture::None, g.rect, &g);
    }
}

impl GpuFrameBuilder {
    pub fn new() -> Self {
        GpuFrameBuilder {
            paths: Atlas::new(1024),
            rasterizer: CoverageRasterizer::new(),
            frames: 0,
            spare: Vec::new(),
        }
    }

    /// The scene for a target of `width` × `height` device pixels; tiles refer to `atlas`'s pages
    /// (`GpuTexture::Atlas`) and to `path_atlas()`'s.
    pub fn build(&mut self, scene: &Scene, atlas: &Atlas, width: i32, height: i32) -> GpuFrame {
        let mut frame = GpuFrame {
            width: width.max(0),
            height: height.max(0),
            ..Default::default()
        };
        if frame.width == 0 || frame.height == 0 {
            return frame;
        }
        self.paths.begin_frame();
        let target = IRect::new(0, 0, frame.width, frame.height);
        let mut writer = Writer {
            frame: &mut frame,
            pending: Vec::new(),
            atlas,
            paths: &mut self.paths,
            rasterizer: &mut self.rasterizer,
            spare: &mut self.spare,
            full: target,
        };
        for p in scene.primitives() {
            let visible = pixels_covering(&p.mask().bounds, &target);
            if !visible.is_empty() {
                writer.add(p, &visible);
            }
        }
        writer.finish();
        // Paths not drawn for a while leave the path atlas (pages left empty are packed again).
        self.frames += 1;
        if self.frames.is_multiple_of(64) {
            self.paths.collect_garbage(128);
        }
        frame
    }

    pub fn path_atlas(&self) -> &Atlas {
        &self.paths
    }

    pub fn path_atlas_mut(&mut self) -> &mut Atlas {
        &mut self.paths
    }
}
