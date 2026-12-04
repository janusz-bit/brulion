//! The text system (`text/textsystem.cpp`, docs/ATRAMENT.md "Text"): fonts, a cache of paragraph
//! layouts and the glyph rasterizer that fills the atlas. One per App.
//!
//! Glyphs are rasterized from the fonts' outlines (read-fonts, in font units) with the coverage
//! rasterizer (`atrament_base::CoverageRasterizer`) at the device size, unhinted, with the pen's
//! x position's fraction quantized to quarters of a pixel (four variants of a glyph at most), as
//! Zed does. Each tile's bitmap is placed relative to the pen position rounded down in x and to
//! the nearest pixel in y.
//!
//! Layouts are cached by (text, runs, paragraph style); the cache is generational: what a frame
//! used survives `end_frame()`, the rest of the previous generation is dropped.

use std::collections::HashMap;
use std::sync::Arc;

use atrament_base::{CoverageRasterizer, HASH_SEED, Point, hash_combine, hash_float, hash_str};
use atrament_scene::{Atlas, AtlasBitmap, AtlasKind, AtlasTile};
use harfrust::GlyphId;
use read_fonts::model::glyph::outline::{DrawMemory, DrawOptions, PathSink};

use crate::color::rasterize_color_glyph;
use crate::fonts::{FaceId, FontCollection};
use crate::layout::{FontRun, ParagraphStyle, TextLayout, layout_paragraph, rewrap_paragraph};

/// Glyph sizes are quantized to 1/16 px (a cache key, and the size actually drawn).
const SIZE_STEPS: f32 = 16.0;
/// Larger glyphs are not rasterized (a 4096 px glyph would be a 16 MB bitmap).
const MAX_GLYPH_PIXELS: f32 = 2048.0;
const MAX_PLACEMENTS: usize = 1 << 16;
const GLYPH_KEY_TAG: u64 = 0x6174_7261_676c_7970; // "atraglyp"

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GlyphImage {
    pub tile: AtlasTile,
    /// The bitmap's top-left relative to the pen (whole device pixels; top is negative above the
    /// baseline).
    pub left: i32,
    pub top: i32,
    /// A Color tile (colour emoji); else Alpha.
    pub color: bool,
}

/// The coverage bitmap of one glyph: A8, `left`/`top` as in `GlyphImage`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GlyphBitmap {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    pub coverage: Vec<u8>,
}

#[derive(Clone, Copy)]
enum Op {
    Move(Point),
    Line(Point),
    Quad(Point, Point),
    Cubic(Point, Point, Point),
    Close,
}

/// An outline recorded in font units (y up), with the bounds of its points.
#[derive(Default)]
struct Outline {
    commands: Vec<Op>,
    min: Point,
    max: Point,
    empty: bool,
}

impl Outline {
    fn new() -> Self {
        Outline {
            empty: true,
            ..Default::default()
        }
    }

    fn point(&mut self, x: f32, y: f32) -> Point {
        if self.empty {
            self.min = Point { x, y };
            self.max = Point { x, y };
            self.empty = false;
        } else {
            self.min.x = self.min.x.min(x);
            self.max.x = self.max.x.max(x);
            self.min.y = self.min.y.min(y);
            self.max.y = self.max.y.max(y);
        }
        Point { x, y }
    }
}

impl PathSink for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.point(x, y);
        self.commands.push(Op::Move(p));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.point(x, y);
        self.commands.push(Op::Line(p));
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        let c = self.point(cx0, cy0);
        let p = self.point(x, y);
        self.commands.push(Op::Quad(c, p));
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let c0 = self.point(cx0, cy0);
        let c1 = self.point(cx1, cy1);
        let p = self.point(x, y);
        self.commands.push(Op::Cubic(c0, c1, p));
    }
    fn close(&mut self) {
        self.commands.push(Op::Close);
    }
}

fn quantized_size(device_pixel_size: f32) -> f32 {
    (device_pixel_size * SIZE_STEPS + 0.5).floor() / SIZE_STEPS
}

/// The coverage bitmap of one glyph at `device_pixel_size` with the pen's x fraction
/// `subpixel_offset_x`; empty for a glyph without an outline (a space) and for input that is not
/// usable (no face, no such glyph, a size that is not a positive number up to 2048 px).
pub fn rasterize_glyph(
    fonts: &FontCollection,
    face: FaceId,
    glyph: u32,
    device_pixel_size: f32,
    subpixel_offset_x: f32,
) -> GlyphBitmap {
    let mut out = GlyphBitmap::default();
    let Some(font) = fonts.font(face) else {
        return out;
    };
    if !device_pixel_size.is_finite()
        || device_pixel_size <= 0.0
        || device_pixel_size > MAX_GLYPH_PIXELS
        || !subpixel_offset_x.is_finite()
    {
        return out;
    }
    let mut outline = Outline::new();
    let drawn = font
        .outline_glyphs()
        .get(GlyphId::new(glyph))
        .map(|g| g.draw(&DrawOptions::new(), DrawMemory::Scratch, &mut outline));
    if !matches!(drawn, Some(Ok(_))) || outline.empty {
        return out;
    }
    let scale = device_pixel_size / fonts.units_per_em(face).max(1) as f32;
    // Device pixels, y down, relative to the pen (rounded down in x by the caller, which passes
    // the fraction as the subpixel offset).
    let left = (outline.min.x * scale + subpixel_offset_x).floor() as i32;
    let right = (outline.max.x * scale + subpixel_offset_x).ceil() as i32;
    let top = (-outline.max.y * scale).floor() as i32;
    let bottom = (-outline.min.y * scale).ceil() as i32;
    let width = right - left;
    let height = bottom - top;
    let limit = 4 * MAX_GLYPH_PIXELS as i32;
    if width <= 0 || height <= 0 || width > limit || height > limit {
        return out;
    }
    let map = |p: Point| Point {
        x: p.x * scale + subpixel_offset_x - left as f32,
        y: -p.y * scale - top as f32,
    };
    let mut raster = CoverageRasterizer::new();
    raster.reset(width, height);
    for c in &outline.commands {
        match *c {
            Op::Move(p) => raster.move_to(map(p)),
            Op::Line(p) => raster.line_to(map(p)),
            Op::Quad(c, p) => raster.quad_to(map(c), map(p)),
            Op::Cubic(c0, c1, p) => raster.cubic_to(map(c0), map(c1), map(p)),
            Op::Close => raster.close(),
        }
    }
    raster.close();
    out.left = left;
    out.top = top;
    out.width = width;
    out.height = height;
    out.coverage = vec![0; width as usize * height as usize];
    raster.accumulate_bytes(&mut out.coverage, width as usize);
    out
}

fn same_float(x: f32, y: f32) -> bool {
    x.to_bits() == y.to_bits() || x == y || (x.is_nan() && y.is_nan())
}

fn same_runs(a: &[FontRun], b: &[FontRun]) -> bool {
    let bits = |x: f32, y: f32| x.to_bits() == y.to_bits();
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.length == y.length
                && x.face == y.face
                && x.style_index == y.style_index
                && x.features == y.features
                && x.language == y.language
                && bits(x.font_size, y.font_size)
                && bits(x.baseline_shift, y.baseline_shift)
                && match (x.inline_box, y.inline_box) {
                    (None, None) => true,
                    (Some(p), Some(q)) => {
                        bits(p.width, q.width)
                            && bits(p.ascent, q.ascent)
                            && bits(p.descent, q.descent)
                    }
                    _ => false,
                }
        })
}

fn same_width(x: Option<f32>, y: Option<f32>) -> bool {
    match (x, y) {
        (None, None) => true,
        (Some(a), Some(b)) => same_float(a, b),
        _ => false,
    }
}

fn same_style(a: &ParagraphStyle, b: &ParagraphStyle) -> bool {
    same_width(a.wrap_width, b.wrap_width)
        && same_float(a.line_height, b.line_height)
        && a.align == b.align
        && a.max_lines == b.max_lines
        && same_width(a.align_width, b.align_width)
        && same_width(a.ellipsis_width, b.ellipsis_width)
}

fn hash_runs(text: &str, runs: &[FontRun]) -> u64 {
    let mut h = hash_str(text, HASH_SEED);
    h = hash_combine(h, runs.len() as u64);
    for run in runs {
        h = hash_combine(h, (run.length as u64) << 32 | run.face as u64);
        h = hash_float(run.font_size, h);
        h = hash_combine(h, run.style_index as u64);
        h = hash_str(&run.features, h);
        h = hash_combine(h, run.features.len() as u64);
        h = hash_str(&run.language, h);
        h = hash_float(run.baseline_shift, h);
        h = hash_combine(h, run.inline_box.is_some() as u64);
        if let Some(b) = run.inline_box {
            h = hash_float(b.width, h);
            h = hash_float(b.ascent, h);
            h = hash_float(b.descent, h);
        }
    }
    h
}

fn hash_style(style: &ParagraphStyle, mut h: u64) -> u64 {
    for w in [style.wrap_width, style.align_width, style.ellipsis_width] {
        h = hash_combine(h, w.is_some() as u64);
        if let Some(w) = w {
            h = hash_float(w, h);
        }
    }
    h = hash_combine(h, style.align as u64);
    h = hash_combine(h, style.max_lines as u64);
    hash_float(style.line_height, h)
}

struct Entry {
    layout: Arc<TextLayout>,
    runs: Vec<FontRun>,
    style: ParagraphStyle,
}

type Map = HashMap<u64, Arc<Entry>>;

/// Fonts, the layout cache and the glyph rasterizer (see the module's documentation).
pub struct TextSystem {
    fonts: FontCollection,
    // GPUI's two generations: what this frame used, and what the previous one did.
    current: Map,
    previous: Map,
    // The same by text and runs only: a layout to rewrap at another width without shaping.
    shaped_current: Map,
    shaped_previous: Map,
    /// The atlas keeps tiles, not where they go relative to the pen.
    placements: HashMap<u64, (i32, i32)>,
    /// Colour glyphs that paint with the text's colour (their tiles keyed by it).
    foreground_glyphs: std::collections::HashSet<(FaceId, u32)>,
    /// The fonts' generation the layouts were made in: another one (a font added, other fallback
    /// families) may draw any of them with other faces.
    fonts_generation: u64,
}

impl std::fmt::Debug for TextSystem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextSystem")
            .field("fonts", &self.fonts)
            .field("cached_layouts", &self.cached_layouts())
            .finish()
    }
}

impl TextSystem {
    pub fn new(fonts: FontCollection) -> Self {
        TextSystem {
            fonts,
            current: Map::new(),
            previous: Map::new(),
            shaped_current: Map::new(),
            shaped_previous: Map::new(),
            placements: HashMap::new(),
            foreground_glyphs: Default::default(),
            fonts_generation: 0,
        }
    }

    pub fn fonts(&self) -> &FontCollection {
        &self.fonts
    }

    /// The fonts, to add faces or change the fallback families (the layouts cached before are
    /// not handed out again).
    pub fn fonts_mut(&mut self) -> &mut FontCollection {
        &mut self.fonts
    }

    /// What `layout()` of `text` and `runs` depends on besides the paragraph style, as a hash: a
    /// text element's measure key for the layout memo.
    pub fn runs_key(text: &str, runs: &[FontRun]) -> u64 {
        hash_runs(text, runs)
    }

    pub fn layout(
        &mut self,
        text: &str,
        runs: &[FontRun],
        style: &ParagraphStyle,
    ) -> Arc<TextLayout> {
        self.layout_with_key(text, runs, style, hash_runs(text, runs))
    }

    fn forget_layouts_unless(&mut self, generation: u64) {
        if generation == self.fonts_generation {
            return;
        }
        self.fonts_generation = generation;
        for map in [
            &mut self.current,
            &mut self.previous,
            &mut self.shaped_current,
            &mut self.shaped_previous,
        ] {
            map.clear();
        }
    }

    /// `layout()` with `runs_key(text, runs)` computed already (a text element's, once a frame).
    pub fn layout_with_key(
        &mut self,
        text: &str,
        runs: &[FontRun],
        style: &ParagraphStyle,
        shaped_key: u64,
    ) -> Arc<TextLayout> {
        self.forget_layouts_unless(self.fonts.generation());
        let key = hash_style(style, shaped_key);
        let matches = |e: &Entry| {
            e.layout.text() == text && same_runs(runs, &e.runs) && same_style(&e.style, style)
        };
        if let Some(e) = self.current.get(&key)
            && matches(e)
        {
            return e.layout.clone();
        }
        if let Some(e) = self.previous.get(&key)
            && matches(e)
        {
            let entry = self.previous.remove(&key).expect("found above");
            self.current.insert(key, entry.clone());
            self.shaped_current.insert(shaped_key, entry.clone());
            return entry.layout.clone();
        }
        // A layout of the same text and runs (at another width, say), to rewrap without shaping.
        let shaped = [&self.shaped_current, &self.shaped_previous]
            .into_iter()
            .find_map(|m| {
                m.get(&shaped_key)
                    .filter(|e| e.layout.text() == text && same_runs(runs, &e.runs))
                    .map(|e| e.layout.clone())
            });
        let layout = match shaped {
            Some(shaped) => rewrap_paragraph(&self.fonts, &shaped, runs, style),
            None => layout_paragraph(&self.fonts, text, runs, style),
        };
        let entry = Arc::new(Entry {
            layout: Arc::new(layout),
            runs: runs.to_vec(),
            style: style.clone(),
        });
        self.current.insert(key, entry.clone());
        self.shaped_current.insert(shaped_key, entry.clone());
        entry.layout.clone()
    }

    /// The tile of a glyph at `device_pixel_size` (the font size × the scale factor) and subpixel
    /// variant `subpixel_x` (0–3: the pen's x fraction in quarters). Empty glyphs (a space) give
    /// an empty tile; none for a face the collection does not have or an atlas that is full.
    pub fn glyph(
        &mut self,
        atlas: &mut Atlas,
        face: FaceId,
        glyph: u32,
        device_pixel_size: f32,
        subpixel_x: i32,
    ) -> Option<GlyphImage> {
        self.glyph_in(
            atlas,
            face,
            glyph,
            device_pixel_size,
            subpixel_x,
            atrament_base::BLACK,
        )
    }

    /// `glyph` for a text of `foreground` colour: a colour glyph that paints with the foreground
    /// (COLR's palette index 0xFFFF) is painted in it and has a tile of its own per colour; any
    /// other glyph is the same for every colour.
    pub fn glyph_in(
        &mut self,
        atlas: &mut Atlas,
        face: FaceId,
        glyph: u32,
        device_pixel_size: f32,
        subpixel_x: i32,
        foreground: atrament_base::Color,
    ) -> Option<GlyphImage> {
        if face as usize >= self.fonts.face_count() {
            return None;
        }
        if !device_pixel_size.is_finite() || device_pixel_size <= 0.0 {
            return Some(GlyphImage::default()); // nothing to draw
        }
        let size = quantized_size(device_pixel_size.min(MAX_GLYPH_PIXELS));
        let subpixel_x = subpixel_x.clamp(0, 3);
        let mut key = hash_combine(GLYPH_KEY_TAG, face as u64);
        key = hash_combine(key, glyph as u64);
        key = hash_combine(key, (size * SIZE_STEPS) as u64);
        key = hash_combine(key, subpixel_x as u64);
        let plain_key = key;
        let colored = |key: u64| {
            let mut k = key;
            for c in [foreground.r, foreground.g, foreground.b, foreground.a] {
                k = hash_combine(k, c.to_bits() as u64);
            }
            k
        };
        if self.foreground_glyphs.contains(&(face, glyph)) {
            key = colored(plain_key);
        }
        let image_of = |tile: AtlasTile, (left, top): (i32, i32)| GlyphImage {
            tile,
            left,
            top,
            color: tile.kind == AtlasKind::Color,
        };
        // Seen before (nearly every glyph of a frame): two lookups.
        if let Some(&placement) = self.placements.get(&key)
            && let Some(seen) = atlas.find(key)
        {
            return Some(image_of(seen, placement));
        }
        let offset = subpixel_x as f32 / 4.0;
        let fonts = &self.fonts;
        let mut made = None;
        let fg = [foreground.r, foreground.g, foreground.b, foreground.a];
        if fonts.has_color_glyphs(face)
            && let Some(bitmap) = rasterize_color_glyph(fonts, face, glyph, size, offset, fg)
        {
            if bitmap.uses_foreground && key == plain_key {
                // (First seen: from now on keyed by the colour too.)
                self.foreground_glyphs.insert((face, glyph));
                key = colored(plain_key);
            }
            let placement = (bitmap.left, bitmap.top);
            let tile = atlas.get_or_insert(key, AtlasKind::Color, || {
                Some(AtlasBitmap {
                    width: bitmap.width,
                    height: bitmap.height,
                    bytes_per_pixel: 4,
                    pixels: bitmap.rgba,
                })
            })?;
            self.placements.insert(key, placement);
            return Some(image_of(tile, placement));
        }
        let tile = atlas.get_or_insert(key, AtlasKind::Alpha, || {
            let bitmap = rasterize_glyph(fonts, face, glyph, size, offset);
            made = Some((bitmap.left, bitmap.top));
            Some(AtlasBitmap {
                width: bitmap.width,
                height: bitmap.height,
                bytes_per_pixel: 1,
                pixels: bitmap.coverage,
            })
        })?;
        let placement = match made.or_else(|| self.placements.get(&key).copied()) {
            Some(p) => p,
            None => {
                // The tile came from another text system sharing the atlas: measure it again.
                let bitmap = rasterize_glyph(fonts, face, glyph, size, offset);
                (bitmap.left, bitmap.top)
            }
        };
        self.placements.insert(key, placement);
        Some(image_of(tile, placement))
    }

    /// Ends a frame of the layout cache.
    pub fn end_frame(&mut self) {
        // Placements are measured again when needed: a bound on what glyphs long gone leave behind.
        if self.placements.len() > MAX_PLACEMENTS {
            self.placements.clear();
        }
        self.previous = std::mem::take(&mut self.current);
        self.shaped_previous = std::mem::take(&mut self.shaped_current);
    }

    pub fn cached_layouts(&self) -> usize {
        self.current.len() + self.previous.len()
    }
}
