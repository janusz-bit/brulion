//! The primitives and the scene (`src/atrament/scene/scene.h`). Kinds, after GPUI's: quads
//! (rounded rectangles with borders and a fill), shadows (blurred rounded rectangles), monochrome
//! sprites (glyphs: atlas coverage × a colour), colour sprites (colour glyphs, icons: atlas RGBA),
//! pictures (an RGBA image scaled into a rectangle), paths (filled polygons) and underlines
//! (straight or wavy).

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use atrament_base::{
    Color, Corners, Edges, FillRule, HASH_SEED, Pixel, Point, Rect, fmax, fmin, hash_combine,
    hash_float,
};

use crate::atlas::AtlasTile;

/// The visible part; primitives are cut to it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ContentMask {
    pub bounds: Rect,
}

impl ContentMask {
    pub const fn new(bounds: Rect) -> Self {
        ContentMask { bounds }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BackgroundKind {
    #[default]
    Solid,
    LinearGradient,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Background {
    pub kind: BackgroundKind,
    /// Solid; the gradient's start.
    pub color: Color,
    /// The gradient's end.
    pub color2: Color,
    /// Direction of a gradient in degrees, CSS's convention: 0 = to the top, 90 = to the right.
    pub angle: f32,
}

impl Default for Background {
    fn default() -> Self {
        Background {
            kind: BackgroundKind::Solid,
            color: Color::default(),
            color2: Color::default(),
            angle: 180.0,
        }
    }
}

impl Background {
    pub fn solid(c: Color) -> Self {
        Background {
            kind: BackgroundKind::Solid,
            color: c,
            color2: c,
            angle: 180.0,
        }
    }
    pub fn linear(angle_degrees: f32, from: Color, to: Color) -> Self {
        Background {
            kind: BackgroundKind::LinearGradient,
            color: from,
            color2: to,
            angle: angle_degrees,
        }
    }
    pub fn is_transparent(&self) -> bool {
        self.color.is_transparent()
            && (self.kind == BackgroundKind::Solid || self.color2.is_transparent())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quad {
    pub bounds: Rect,
    pub mask: ContentMask,
    pub background: Background,
    pub border_color: Color,
    pub border_widths: Edges,
    pub corner_radii: Corners,
}

/// A blurred rounded rectangle — box-shadow's shape after offset and spread are applied to
/// `bounds`. It spreads `blur_radius` (CSS's blur, σ = blur / 2) beyond them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shadow {
    pub bounds: Rect,
    pub mask: ContentMask,
    pub corner_radii: Corners,
    pub color: Color,
    pub blur_radius: f32,
}

/// Coverage from an Alpha atlas tile, tinted. `bounds` is in whole device pixels, the tile's size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MonochromeSprite {
    pub bounds: Rect,
    pub mask: ContentMask,
    pub color: Color,
    pub tile: AtlasTile,
}

/// Premultiplied colour from a Color atlas tile, scaled into `bounds`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorSprite {
    pub bounds: Rect,
    pub mask: ContentMask,
    pub tile: AtlasTile,
    pub opacity: f32,
    pub grayscale: bool,
}

impl Default for ColorSprite {
    fn default() -> Self {
        ColorSprite {
            bounds: Rect::default(),
            mask: ContentMask::default(),
            tile: AtlasTile::default(),
            opacity: 1.0,
            grayscale: false,
        }
    }
}

static NEXT_IMAGE_ID: AtomicU64 = AtomicU64::new(1);

/// A decoded picture, premultiplied RGBA8, shared by every frame that shows it.
#[derive(Debug, Default)]
pub struct ImageData {
    pub width: i32,
    pub height: i32,
    /// width × height
    pub pixels: Vec<Pixel>,
    /// Unique for the process: a GPU renderer keys its texture cache with it.
    pub id: u64,
}

impl ImageData {
    /// The pixels cut or padded (transparent) to width × height.
    pub fn new(width: i32, height: i32, mut pixels: Vec<Pixel>) -> Arc<ImageData> {
        pixels.resize(
            width.max(0) as usize * height.max(0) as usize,
            Pixel::default(),
        );
        Arc::new(ImageData {
            width,
            height,
            pixels,
            id: NEXT_IMAGE_ID.fetch_add(1, Ordering::Relaxed),
        })
    }
}

#[derive(Clone, Debug)]
pub struct Picture {
    pub bounds: Rect,
    pub mask: ContentMask,
    pub corner_radii: Corners,
    pub image: Option<Arc<ImageData>>,
    /// The part of the image to show, in its pixels (empty: all of it).
    pub source: Rect,
    pub opacity: f32,
    pub grayscale: bool,
}

impl Default for Picture {
    fn default() -> Self {
        Picture {
            bounds: Rect::default(),
            mask: ContentMask::default(),
            corner_radii: Corners::default(),
            image: None,
            source: Rect::default(),
            opacity: 1.0,
            grayscale: false,
        }
    }
}

/// The same image object: another with the same pixels is another picture.
impl PartialEq for Picture {
    fn eq(&self, o: &Self) -> bool {
        let same_image = match (&self.image, &o.image) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        };
        self.bounds == o.bounds
            && self.mask == o.mask
            && self.corner_radii == o.corner_radii
            && same_image
            && self.source == o.source
            && self.opacity == o.opacity
            && self.grayscale == o.grayscale
    }
}

/// A filled polygon, possibly of several contours: non-zero unless `fill_rule` says even-odd (SVG's
/// fill-rule). Points in device pixels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PathPrimitive {
    pub mask: ContentMask,
    pub color: Color,
    /// Of all points.
    pub bounds: Rect,
    pub points: Vec<Point>,
    /// The index one past each contour's last point.
    pub contour_ends: Vec<u32>,
    pub fill_rule: FillRule,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Underline {
    /// Its extent: x span, y from the top of the line's ink to the bottom of the wave.
    pub bounds: Rect,
    pub mask: ContentMask,
    pub color: Color,
    pub thickness: f32,
    pub wavy: bool,
}

impl Default for Underline {
    fn default() -> Self {
        Underline {
            bounds: Rect::default(),
            mask: ContentMask::default(),
            color: Color::default(),
            thickness: 1.0,
            wavy: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Primitive {
    Quad(Quad),
    Shadow(Shadow),
    MonochromeSprite(MonochromeSprite),
    ColorSprite(ColorSprite),
    Picture(Picture),
    Path(PathPrimitive),
    Underline(Underline),
}

impl Primitive {
    pub fn mask(&self) -> &ContentMask {
        match self {
            Primitive::Quad(p) => &p.mask,
            Primitive::Shadow(p) => &p.mask,
            Primitive::MonochromeSprite(p) => &p.mask,
            Primitive::ColorSprite(p) => &p.mask,
            Primitive::Picture(p) => &p.mask,
            Primitive::Path(p) => &p.mask,
            Primitive::Underline(p) => &p.mask,
        }
    }

    /// The variant's index (std::variant::index() of the C++).
    pub fn kind_index(&self) -> usize {
        match self {
            Primitive::Quad(_) => 0,
            Primitive::Shadow(_) => 1,
            Primitive::MonochromeSprite(_) => 2,
            Primitive::ColorSprite(_) => 3,
            Primitive::Picture(_) => 4,
            Primitive::Path(_) => 5,
            Primitive::Underline(_) => 6,
        }
    }

    /// The bounds it can touch, before its mask.
    pub fn bounds(&self) -> Rect {
        match self {
            Primitive::Quad(p) => p.bounds,
            Primitive::Shadow(p) => p.bounds.dilated(p.blur_radius * 1.5 + 1.0),
            Primitive::MonochromeSprite(p) => p.bounds,
            Primitive::ColorSprite(p) => p.bounds,
            Primitive::Picture(p) => p.bounds,
            Primitive::Path(p) => p.bounds,
            Primitive::Underline(p) => p.bounds,
        }
    }

    /// What it can touch on screen: its bounds cut by its mask.
    pub fn visible_bounds(&self) -> Rect {
        self.bounds().intersected(&self.mask().bounds)
    }
}

macro_rules! primitive_from {
    ($($t:ident => $v:ident),*) => {
        $(impl From<$t> for Primitive {
            fn from(p: $t) -> Primitive {
                Primitive::$v(p)
            }
        })*
    };
}
primitive_from!(Quad => Quad, Shadow => Shadow, MonochromeSprite => MonochromeSprite,
    ColorSprite => ColorSprite, Picture => Picture, PathPrimitive => Path, Underline => Underline);

/// The bounds a primitive can touch, before its mask.
pub fn primitive_bounds(p: &Primitive) -> Rect {
    p.bounds()
}

#[derive(Clone, Debug, Default)]
pub struct Scene {
    primitives: Vec<Primitive>,
    damage: Option<Rect>,
}

impl Scene {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn clear(&mut self) {
        self.primitives.clear();
        self.damage = None;
    }
    pub fn insert(&mut self, p: impl Into<Primitive>) {
        self.primitives.push(p.into());
    }
    pub fn primitives(&self) -> &[Primitive] {
        &self.primitives
    }
    pub fn len(&self) -> usize {
        self.primitives.len()
    }
    pub fn is_empty(&self) -> bool {
        self.primitives.is_empty()
    }
    /// The union of every primitive's visible bounds.
    pub fn bounds(&self) -> Rect {
        self.primitives.iter().fold(Rect::default(), |total, p| {
            total.united(&p.visible_bounds())
        })
    }
    /// The pixels that differ from the frame presented before it (device px; none: all of them),
    /// for a platform that draws only those.
    pub fn damage(&self) -> Option<Rect> {
        self.damage
    }
    pub fn set_damage(&mut self, damage: Option<Rect>) {
        self.damage = damage;
    }
}

/// Equal primitives hash alike (their kind and bounds; equality settles the rest).
fn primitive_hash(p: &Primitive) -> u64 {
    let b = p.bounds();
    let mut h = hash_combine(HASH_SEED, p.kind_index() as u64);
    for v in [b.left(), b.top(), b.width(), b.height()] {
        h = hash_float(v, h);
    }
    h
}

/// The pixels two frames' scenes differ in: the union of the visible bounds (cut by their masks)
/// of the primitives in one and not in the other — compared by value, whatever their order; empty
/// when they are the same.
pub fn scene_damage(before: &Scene, after: &Scene) -> Rect {
    let earlier = before.primitives();
    let later = after.primitives();
    // Two frames mostly share a start and an end in the same order: those pair up as they are;
    // only what lies between is matched by value.
    let shorter = earlier.len().min(later.len());
    let head = earlier
        .iter()
        .zip(later)
        .take(shorter)
        .take_while(|(a, b)| a == b)
        .count();
    let tail = earlier
        .iter()
        .rev()
        .zip(later.iter().rev())
        .take(shorter - head)
        .take_while(|(a, b)| a == b)
        .count();
    let earlier_end = earlier.len() - tail;
    let later_end = later.len() - tail;
    let mut by_hash: HashMap<u64, Vec<usize>> = HashMap::with_capacity(earlier_end - head);
    for (i, p) in earlier.iter().enumerate().take(earlier_end).skip(head) {
        by_hash.entry(primitive_hash(p)).or_default().push(i);
    }
    let mut matched = vec![false; earlier.len()];
    let mut damage = Rect::default();
    for p in &later[head..later_end] {
        let same = by_hash
            .get(&primitive_hash(p))
            .and_then(|c| c.iter().copied().find(|&i| !matched[i] && earlier[i] == *p));
        match same {
            Some(i) => matched[i] = true,
            None => damage = damage.united(&p.visible_bounds()),
        }
    }
    for i in head..earlier_end {
        if !matched[i] {
            damage = damage.united(&earlier[i].visible_bounds());
        }
    }
    damage
}

/// Builds a PathPrimitive: move_to/line_to/curves in device pixels, flattened to lines.
#[derive(Clone, Debug, Default)]
pub struct PathBuilder {
    points: Vec<Point>,
    ends: Vec<u32>,
    current: Point,
    open: bool,
}

impl PathBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn move_to(&mut self, p: Point) {
        self.close();
        self.points.push(p);
        self.current = p;
        self.open = true;
    }

    pub fn line_to(&mut self, p: Point) {
        if !self.open {
            self.move_to(p);
            return;
        }
        self.points.push(p);
        self.current = p;
    }

    pub fn quad_to(&mut self, c: Point, p: Point) {
        let p0 = self.current;
        let d = p0 - c * 2.0 + p;
        let n = (((d.x * d.x + d.y * d.y).sqrt() / 0.8).sqrt().ceil() as i32).clamp(1, 64);
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let mt = 1.0 - t;
            self.line_to(p0 * (mt * mt) + c * (2.0 * mt * t) + p * (t * t));
        }
    }

    pub fn cubic_to(&mut self, c1: Point, c2: Point, p: Point) {
        let p0 = self.current;
        let d1 = p0 - c1 * 2.0 + c2;
        let d2 = c1 - c2 * 2.0 + p;
        let dd = fmax(
            (d1.x * d1.x + d1.y * d1.y).sqrt(),
            (d2.x * d2.x + d2.y * d2.y).sqrt(),
        );
        let n = ((dd * 3.0 / 0.8).sqrt().ceil() as i32).clamp(1, 96);
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let mt = 1.0 - t;
            self.line_to(
                p0 * (mt * mt * mt)
                    + c1 * (3.0 * mt * mt * t)
                    + c2 * (3.0 * mt * t * t)
                    + p * (t * t * t),
            );
        }
    }

    /// An arc of the circle around `center`, from angle a0 to a1 (radians, clockwise in y-down).
    pub fn arc_to(&mut self, center: Point, radius: f32, a0: f32, a1: f32) {
        let sweep = a1 - a0;
        let n = ((sweep.abs() * fmax(radius, 1.0).sqrt() * 1.2).ceil() as i32).clamp(2, 256);
        for i in 0..=n {
            let a = a0 + sweep * i as f32 / n as f32;
            let p = Point {
                x: center.x + radius * a.cos(),
                y: center.y + radius * a.sin(),
            };
            if i == 0 && !self.open {
                self.move_to(p);
            } else {
                self.line_to(p);
            }
        }
    }

    pub fn close(&mut self) {
        if self.open {
            self.ends.push(self.points.len() as u32);
            self.open = false;
        }
    }

    pub fn build(mut self, color: Color, mask: ContentMask) -> PathPrimitive {
        self.close();
        let mut path = PathPrimitive {
            color,
            mask,
            ..Default::default()
        };
        if let Some(first) = self.points.first() {
            let (mut l, mut t, mut r, mut b) = (first.x, first.y, first.x, first.y);
            for p in &self.points {
                l = fmin(l, p.x);
                t = fmin(t, p.y);
                r = fmax(r, p.x);
                b = fmax(b, p.y);
            }
            path.bounds = Rect::from_ltrb(l, t, r, b);
        }
        path.points = self.points;
        path.contour_ends = self.ends;
        path
    }
}
