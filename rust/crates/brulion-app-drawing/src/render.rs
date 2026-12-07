//! Pure render-plan preparation, 2D transforms, colour mapping and dark-mode pixel filtering
//! (`src/app/drawing/drawingrender.{h,cpp}`): everything `DrawingCanvas` and previews share,
//! without `QPainter` or `QtSvg`.
//!
//! Host renderers (`QPainter`, `atrament-scene`) execute the [`PaperPlan`] and [`DrawCommand`]s
//! emitted here; `dark_image` applies Excalidraw's `invert(93%) hue-rotate(180deg)` filter to
//! [`Pixels`] bit-for-bit identically to [`brulion_drawing::palette::dark_rgba`].

use std::collections::HashSet;
use std::ops::Mul;
use std::sync::OnceLock;

use brulion_drawing::backdrop::backdrop_index;
use brulion_drawing::edit::TextMetrics;
use brulion_drawing::geom::{Line, Point, Rect, Size, fuzzy_compare, qmax, qmin};
use brulion_drawing::geometry::{
    DRAWING_HATCH_LINES, MAX_HATCH_LINES, Path, PathOp, dash_pattern, element_shape, text_lines,
};
use brulion_drawing::merge::merge_key;
use brulion_drawing::model::{
    Background, Drawing, Element, ElementType, GRID_SPACING, LINE_SPACING, TextAlign, qt_trimmed,
};
use brulion_drawing::palette::{
    FALLBACK_INK, Ink, Rgba, dark_color, dark_hue_matrix, dark_invert_channel, display_ink,
    display_paper, display_rule, parse_color,
};
use brulion_drawing::stroke::{outline_options, stroke_outline};
use brulion_drawing::svgwrite::{
    IMAGE_PLACEHOLDER_EDGE, IMAGE_PLACEHOLDER_FILL, is_monospace_family, picture_rect, safe_color,
    safe_data_url,
};
use brulion_qt::base64;
use brulion_qtjson::Object;
use brulion_util::pixels::{Pixels, from_straight_rgba, straight_rgba};

/// An 8-bit straight RGBA colour (`QColor` value without QtGui).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Color { r, g, b, a }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Color { r, g, b, a: 255 }
    }

    pub fn from_palette_rgba(c: Rgba) -> Self {
        Color {
            r: c.r.clamp(0, 255) as u8,
            g: c.g.clamp(0, 255) as u8,
            b: c.b.clamp(0, 255) as u8,
            a: c.a.clamp(0, 255) as u8,
        }
    }

    pub const fn to_palette_rgba(self) -> Rgba {
        Rgba::new(self.r as i32, self.g as i32, self.b as i32, self.a as i32)
    }

    /// Parses CSS hex (`#rgb`, `#rrggbb`, `#rrggbbaa`, alpha last — `drawingrender.h` `toQColor`).
    pub fn from_css_hex(hex: &str) -> Option<Self> {
        parse_color(hex).map(Self::from_palette_rgba)
    }

    /// Parses text as `QColor::fromString` reads it (`#rgb`, `#rrggbb`, `#aarrggbb`, SVG names).
    pub fn from_qt_string(text: &str) -> Option<Self> {
        let c = brulion_util::colors::parse_color(text)?;
        let ch = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        Some(Color::rgba(ch(c.r), ch(c.g), ch(c.b), ch(c.a)))
    }

    /// An ink's colour with its opacity folded into alpha (`drawingrender.h` `toQColor(Ink)`).
    pub fn from_ink(ink: &Ink) -> Self {
        let fallback = parse_color(FALLBACK_INK).unwrap_or(Rgba::new(0x1e, 0x1e, 0x1e, 255));
        let c = parse_color(&ink.color).unwrap_or(fallback);
        let factor = f64::from(ink.opacity.clamp(0, 100)) / 100.0;
        let alpha = (f64::from(c.a.clamp(0, 255)) * factor)
            .round()
            .clamp(0.0, 255.0) as u8;
        Color::rgba(
            c.r.clamp(0, 255) as u8,
            c.g.clamp(0, 255) as u8,
            c.b.clamp(0, 255) as u8,
            alpha,
        )
    }

    /// `QColor::fromHslF(h, s, l, a)` ported from Qt 6's 16-bit HSL → RGB conversion.
    pub fn from_hsl_f(h: f32, s: f32, l: f32, a: f32) -> Self {
        let hue16 = (f64::from(h.clamp(0.0, 1.0)) * 36000.0).round() as u16;
        let sat16 = (f64::from(s.clamp(0.0, 1.0)) * 65535.0).round() as u16;
        let lig16 = (f64::from(l.clamp(0.0, 1.0)) * 65535.0).round() as u16;
        let alp16 = (f64::from(a.clamp(0.0, 1.0)) * 65535.0).round() as u16;
        let hd = if hue16 == 36000 {
            0.0
        } else {
            f64::from(hue16) / 36000.0
        };
        let sd = f64::from(sat16) / 65535.0;
        let ld = f64::from(lig16) / 65535.0;
        let (r, g, b) = if sd == 0.0 {
            (ld, ld, ld)
        } else {
            let temp2 = if ld < 0.5 {
                ld * (1.0 + sd)
            } else {
                ld + sd - ld * sd
            };
            let temp1 = 2.0 * ld - temp2;
            let chan = |mut t: f64| -> f64 {
                if t < 0.0 {
                    t += 1.0;
                } else if t > 1.0 {
                    t -= 1.0;
                }
                if t * 6.0 < 1.0 {
                    temp1 + (temp2 - temp1) * 6.0 * t
                } else if t * 2.0 < 1.0 {
                    temp2
                } else if t * 3.0 < 2.0 {
                    temp1 + (temp2 - temp1) * (2.0 / 3.0 - t) * 6.0
                } else {
                    temp1
                }
            };
            (chan(hd + 1.0 / 3.0), chan(hd), chan(hd - 1.0 / 3.0))
        };
        let to_u8 = |v: f64| -> u8 { ((v.clamp(0.0, 1.0) * 65535.0).round() as u16 >> 8) as u8 };
        Color::rgba(to_u8(r), to_u8(g), to_u8(b), (alp16 >> 8) as u8)
    }

    pub fn with_alpha_factor(self, factor: f64) -> Self {
        let a = (f64::from(self.a) * factor.clamp(0.0, 1.0))
            .round()
            .clamp(0.0, 255.0) as u8;
        Color { a, ..self }
    }

    /// `#rrggbb` lower-case (`QColor::name(QColor::HexRgb)`).
    pub fn hex_rgb(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    /// `#aarrggbb` lower-case (`QColor::name(QColor::HexArgb)`).
    pub fn hex_argb(self) -> String {
        format!("#{:02x}{:02x}{:02x}{:02x}", self.a, self.r, self.g, self.b)
    }

    /// `#rrggbb` when opaque, else `#aarrggbb` (QML's colour string format).
    pub fn name(self) -> String {
        if self.a == 255 {
            self.hex_rgb()
        } else {
            self.hex_argb()
        }
    }
}

/// A 2D affine transform with Qt's `QTransform` row-vector multiplication semantics:
/// `x' = x * m11 + y * m21 + dx`, `y' = x * m12 + y * m22 + dy`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Affine2D {
    pub m11: f64,
    pub m12: f64,
    pub m21: f64,
    pub m22: f64,
    pub dx: f64,
    pub dy: f64,
}

impl Default for Affine2D {
    fn default() -> Self {
        Self::identity()
    }
}

impl Affine2D {
    pub const fn identity() -> Self {
        Affine2D {
            m11: 1.0,
            m12: 0.0,
            m21: 0.0,
            m22: 1.0,
            dx: 0.0,
            dy: 0.0,
        }
    }

    /// Pre-multiplies a translation (`QTransform::translate`).
    pub fn translate(&mut self, tx: f64, ty: f64) -> &mut Self {
        self.dx += tx * self.m11 + ty * self.m21;
        self.dy += ty * self.m22 + tx * self.m12;
        self
    }

    /// Pre-multiplies a scale (`QTransform::scale`).
    pub fn scale(&mut self, sx: f64, sy: f64) -> &mut Self {
        self.m11 *= sx;
        self.m12 *= sx;
        self.m21 *= sy;
        self.m22 *= sy;
        self
    }

    /// Pre-multiplies a clockwise rotation in radians (`QTransform::rotateRadians`).
    pub fn rotate_radians(&mut self, angle: f64) -> &mut Self {
        let (s, c) = (angle.sin(), angle.cos());
        let tm11 = c * self.m11 + s * self.m21;
        let tm12 = c * self.m12 + s * self.m22;
        let tm21 = -s * self.m11 + c * self.m21;
        let tm22 = -s * self.m12 + c * self.m22;
        self.m11 = tm11;
        self.m12 = tm12;
        self.m21 = tm21;
        self.m22 = tm22;
        self
    }

    /// Composes `self` followed by `other` (`self * other` in `QTransform`).
    pub fn then(self, other: Affine2D) -> Affine2D {
        Affine2D {
            m11: self.m11 * other.m11 + self.m12 * other.m21,
            m12: self.m11 * other.m12 + self.m12 * other.m22,
            m21: self.m21 * other.m11 + self.m22 * other.m21,
            m22: self.m21 * other.m12 + self.m22 * other.m22,
            dx: self.dx * other.m11 + self.dy * other.m21 + other.dx,
            dy: self.dx * other.m12 + self.dy * other.m22 + other.dy,
        }
    }

    /// Returns the inverse transform, or `None` when singular (`QTransform::inverted`).
    pub fn inverted(&self) -> Option<Affine2D> {
        let det = self.m11 * self.m22 - self.m12 * self.m21;
        if !det.is_finite() || fuzzy_compare(det, 0.0) {
            return None;
        }
        let inv = 1.0 / det;
        let m11 = self.m22 * inv;
        let m12 = -self.m12 * inv;
        let m21 = -self.m21 * inv;
        let m22 = self.m11 * inv;
        Some(Affine2D {
            m11,
            m12,
            m21,
            m22,
            dx: -(self.dx * m11 + self.dy * m21),
            dy: -(self.dx * m12 + self.dy * m22),
        })
    }

    pub fn map_point(&self, p: Point) -> Point {
        Point::new(
            p.x * self.m11 + p.y * self.m21 + self.dx,
            p.x * self.m12 + p.y * self.m22 + self.dy,
        )
    }

    /// Maps the four corners of `rect` and returns their axis-aligned bounding box
    /// (`QTransform::mapRect(QRectF)`).
    pub fn map_rect(&self, rect: &Rect) -> Rect {
        let corners = [
            self.map_point(rect.top_left()),
            self.map_point(rect.top_right()),
            self.map_point(rect.bottom_right()),
            self.map_point(rect.bottom_left()),
        ];
        polygon_bounds(&corners)
    }

    pub fn map_polygon(&self, points: &[Point]) -> Vec<Point> {
        points.iter().map(|&p| self.map_point(p)).collect()
    }
}

impl Mul for Affine2D {
    type Output = Affine2D;
    fn mul(self, rhs: Affine2D) -> Affine2D {
        self.then(rhs)
    }
}

/// Axis-aligned bounding box of a polygon (`QPolygonF::boundingRect`).
pub fn polygon_bounds(points: &[Point]) -> Rect {
    let Some(&first) = points.first() else {
        return Rect::default();
    };
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (first.x, first.x, first.y, first.y);
    for &p in &points[1..] {
        min_x = qmin(min_x, p.x);
        max_x = qmax(max_x, p.x);
        min_y = qmin(min_y, p.y);
        max_y = qmax(max_y, p.y);
    }
    Rect::from_points(Point::new(min_x, min_y), Point::new(max_x, max_y))
}

/// The outline polygon of a freehand stroke turned into quadratic midpoint curves
/// (`drawingrender.h` `outlinePath`).
pub fn outline_path(outline: &[Point]) -> Path {
    let Some(&first) = outline.first() else {
        return Path::new();
    };
    let mut path = Path::with_capacity(outline.len() + 2);
    path.push(PathOp::Move(first));
    let max = outline.len() - 1;
    for (i, &p) in outline.iter().enumerate() {
        let next = if i == max { first } else { outline[i + 1] };
        path.push(PathOp::Quad(p, (p + next) / 2.0));
    }
    path.push(PathOp::Close);
    path
}

/// The unrotated outline path of a freehand stroke (`drawingrender.h` `strokePath`).
pub fn stroke_path(stroke: &Element) -> Path {
    let opts = outline_options(stroke.width, stroke.simulate_pressure, true);
    let pts: Vec<Point> = stroke_outline(&stroke.points, &opts)
        .into_iter()
        .map(|(x, y)| Point::new(x, y))
        .collect();
    outline_path(&pts)
}

/// Translates every control point of `path` by `delta`.
pub fn translate_path(path: &mut Path, delta: Point) {
    for op in path.iter_mut() {
        *op = match *op {
            PathOp::Move(a) => PathOp::Move(a + delta),
            PathOp::Line(a) => PathOp::Line(a + delta),
            PathOp::Quad(a, b) => PathOp::Quad(a + delta, b + delta),
            PathOp::Cubic(a, b, c) => PathOp::Cubic(a + delta, b + delta, c + delta),
            PathOp::Close => PathOp::Close,
        };
    }
}

/// Bounding box of the control points of `path` (empty/null when `path` has no points).
pub fn path_bounds(path: &Path) -> Rect {
    let mut any = false;
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (0.0, 0.0, 0.0, 0.0);
    let mut add = |p: Point| {
        if !p.x.is_finite() || !p.y.is_finite() {
            return;
        }
        if !any {
            min_x = p.x;
            max_x = p.x;
            min_y = p.y;
            max_y = p.y;
            any = true;
        } else {
            min_x = qmin(min_x, p.x);
            max_x = qmax(max_x, p.x);
            min_y = qmin(min_y, p.y);
            max_y = qmax(max_y, p.y);
        }
    };
    for op in path {
        match *op {
            PathOp::Move(a) | PathOp::Line(a) => add(a),
            PathOp::Quad(a, b) => {
                add(a);
                add(b);
            }
            PathOp::Cubic(a, b, c) => {
                add(a);
                add(b);
                add(c);
            }
            PathOp::Close => {}
        }
    }
    if any {
        Rect::from_points(Point::new(min_x, min_y), Point::new(max_x, max_y))
    } else {
        Rect::default()
    }
}

/// Configured app fonts for Excalidraw text elements (`drawingrender.h` `setTextFonts`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextFontConfig {
    pub sans: String,
    pub mono: String,
}

impl TextFontConfig {
    pub fn new(sans: impl Into<String>, mono: impl Into<String>) -> Self {
        TextFontConfig {
            sans: sans.into(),
            mono: mono.into(),
        }
    }

    /// The font family Brulion draws Excalidraw's `family` in (`textFontFamily`).
    pub fn family_for(&self, family: i32, default_sans: &str, default_mono: &str) -> String {
        let mono = is_monospace_family(family);
        let chosen = if mono { &self.mono } else { &self.sans };
        if !chosen.is_empty() {
            return chosen.clone();
        }
        if mono {
            default_mono.to_owned()
        } else {
            default_sans.to_owned()
        }
    }

    /// Rounded, clamped pixel size (`textFont`).
    pub fn pixel_size(size: f64) -> i32 {
        (size.round() as i32).clamp(1, 1000)
    }
}

fn shown_color(stored: &str, dark: bool, fallback: &str) -> Option<Color> {
    let hex = safe_color(stored, fallback);
    if hex.is_empty() {
        return None;
    }
    let resolved = if dark { dark_color(&hex, &hex) } else { hex };
    Color::from_css_hex(&resolved)
}

fn transparent_fill(fill: &str) -> bool {
    let f = qt_trimmed(fill);
    f.is_empty() || f == "transparent" || f == "none"
}

/// An element's paths and resolved light/dark colours ready for painting (`drawingrender.h`
/// `Prepared`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Prepared {
    pub key: String,
    pub version: i32,
    pub nonce: i32,
    pub updated: i64,
    pub area: Path,
    pub ink: Path,
    pub outline: Path,
    pub hatch: Vec<Line>,
    pub hatch_width: f64,
    pub heads: Vec<Path>,
    pub head_filled: Vec<bool>,
    pub bounds: Rect,
    pub light: Option<Color>,
    pub dark: Option<Color>,
    pub fill_light: Option<Color>,
    pub fill_dark: Option<Color>,
}

/// Prepares `element` for painting with at most `hatch_lines` hatch lines
/// (`drawingrender.h` `prepare`).
pub fn prepare(element: &Element, hatch_lines: usize) -> Prepared {
    let mut p = Prepared {
        key: merge_key(element),
        version: element.version,
        nonce: element.version_nonce,
        updated: element.updated,
        ..Prepared::default()
    };
    let shape = element_shape(element, true, hatch_lines);
    if element.r#type == ElementType::Freedraw {
        p.ink = shape.ink;
        p.area = shape.area;
        p.bounds = shape.bounds;
        p.light = Some(Color::from_ink(&display_ink(
            &element.color,
            element.opacity,
            element.tool,
            false,
        )));
        p.dark = Some(Color::from_ink(&display_ink(
            &element.color,
            element.opacity,
            element.tool,
            true,
        )));
    } else {
        p.area = shape.area;
        p.outline = shape.outline;
        p.hatch = shape.hatch;
        p.hatch_width = shape.hatch_width;
        p.heads = shape.heads;
        p.head_filled = shape.head_filled;
        p.bounds = shape.bounds;
        p.light = shown_color(&element.color, false, FALLBACK_INK);
        p.dark = shown_color(&element.color, true, FALLBACK_INK);
    }
    if !transparent_fill(&element.fill) {
        p.fill_light = shown_color(&element.fill, false, "");
        p.fill_dark = shown_color(&element.fill, true, "");
        if element.r#type == ElementType::Freedraw {
            let k = f64::from(element.opacity.clamp(0, 100)) / 100.0;
            p.fill_light = p.fill_light.map(|c| c.with_alpha_factor(k));
            p.fill_dark = p.fill_dark.map(|c| c.with_alpha_factor(k));
        }
    }
    p
}

/// Cache key of a backdrop's dark-inverted raster (`drawingrender.h` `darkPictureKey`).
pub fn dark_picture_key(file_id: &str) -> String {
    format!("{file_id}\x1fdark")
}

/// The `file_id` a picture cache key belongs to (`drawingrender.h` `fileIdOfPictureKey`).
pub fn file_id_of_picture_key(key: &str) -> &str {
    match key.find('\x1f') {
        Some(sep) => &key[..sep],
        None => key,
    }
}

/// Decoded payload of a safe `data:` image URL from `Drawing::files`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PictureDataUrl {
    pub mime_type: String,
    pub bytes: Vec<u8>,
    pub is_svg: bool,
}

/// Extracts and base64-decodes the picture entry for `file_id` from `files`
/// (the pure half of `drawingrender.cpp` `decodePicture`).
pub fn decode_picture_data_url(files: &Object, file_id: &str) -> Option<PictureDataUrl> {
    let url = safe_data_url(files, file_id);
    if url.is_empty() {
        return None;
    }
    let comma = url.find(',')?;
    let header = &url[..comma];
    let mime_type = header
        .strip_prefix("data:")
        .and_then(|rest| rest.split(';').next())
        .unwrap_or("")
        .to_owned();
    let bytes = base64::decode_lenient(&url.as_bytes()[comma + 1..]);
    let is_svg = url.starts_with("data:image/svg+xml");
    Some(PictureDataUrl {
        mime_type,
        bytes,
        is_svg,
    })
}

/// Paper fill and ruled/grid line geometry in item coordinates (`drawingrender.h` `paintPaper`).
#[derive(Debug, Clone, PartialEq)]
pub struct PaperPlan {
    pub paper_color: Color,
    pub rule_color: Color,
    pub horizontal_lines: Vec<Line>,
    pub vertical_lines: Vec<Line>,
}

/// Computes the paper colour and device-pixel-snapped ruled/grid lines for a viewport of `size`
/// showing the scene through `scene_to_item` at device pixel ratio `dpr`.
pub fn paper_plan(
    drawing: &Drawing,
    dark: bool,
    scene_to_item: &Affine2D,
    size: Size,
    dpr: f64,
) -> PaperPlan {
    let paper_color = Color::from_css_hex(&display_paper(&drawing.paper, dark))
        .unwrap_or(Color::rgb(255, 255, 255));
    let rule_color = Color::from_css_hex(&display_rule(dark, &drawing.paper))
        .unwrap_or(Color::rgb(0xc9, 0xd3, 0xe0));
    let mut plan = PaperPlan {
        paper_color,
        rule_color,
        horizontal_lines: Vec::new(),
        vertical_lines: Vec::new(),
    };
    let zoom = scene_to_item.m11;
    let spacing = if drawing.background == Background::Lines {
        LINE_SPACING
    } else {
        GRID_SPACING
    };
    let dpr = if dpr.is_finite() && dpr > 0.0 {
        dpr
    } else {
        1.0
    };
    let Some(item_to_scene) = scene_to_item.inverted() else {
        return plan;
    };
    if drawing.background == Background::Plain || spacing * zoom < 6.0 {
        return plan;
    }
    let visible = item_to_scene.map_rect(&Rect::from_size(Point::new(0.0, 0.0), size));
    let snap = |v: f64| (v * dpr).round() / dpr + 0.5 / dpr;
    emit_rule_coords(visible.top(), visible.bottom(), spacing, |y| {
        let iy = snap(scene_to_item.map_point(Point::new(0.0, y)).y);
        plan.horizontal_lines
            .push(Line::new(Point::new(0.0, iy), Point::new(size.width, iy)));
    });
    if drawing.background == Background::Grid {
        emit_rule_coords(visible.left(), visible.right(), spacing, |x| {
            let ix = snap(scene_to_item.map_point(Point::new(x, 0.0)).x);
            plan.vertical_lines
                .push(Line::new(Point::new(ix, 0.0), Point::new(ix, size.height)));
        });
    }
    plan
}

fn emit_rule_coords(from: f64, to: f64, spacing: f64, mut f: impl FnMut(f64)) {
    let first = (from / spacing).ceil();
    let last = (to / spacing).floor();
    if !first.is_finite() || !last.is_finite() || last < first || last - first > 10_000.0 {
        return;
    }
    for i in 0..=(last - first) as i32 {
        f((first + f64::from(i)) * spacing);
    }
}

/// Path fill rule for backend-agnostic draw commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FillRule {
    EvenOdd,
    Winding,
}

/// Line cap style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineCap {
    Flat,
    Round,
}

/// Line join style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineJoin {
    Miter,
    Round,
}

/// Stroke style for [`DrawCommand::StrokePath`].
#[derive(Debug, Clone, PartialEq)]
pub struct StrokePen {
    pub color: Color,
    pub width: f64,
    pub cap: LineCap,
    pub join: LineJoin,
    /// Dash pattern in scene units (empty = solid).
    pub dashes: Vec<f64>,
}

/// Backend-agnostic draw command emitted for a drawing element (`drawingrender.cpp` `paintElement`).
#[derive(Debug, Clone, PartialEq)]
pub enum DrawCommand {
    FillPath {
        path: Path,
        color: Color,
        fill_rule: FillRule,
        opacity: f64,
    },
    StrokePath {
        path: Path,
        pen: StrokePen,
        opacity: f64,
    },
    StrokeLines {
        lines: Vec<Line>,
        color: Color,
        width: f64,
        opacity: f64,
    },
    DrawText {
        text: String,
        position: Point,
        font_family: i32,
        font_size: f64,
        color: Color,
        opacity: f64,
        rotation_center: Option<Point>,
        angle: f64,
    },
    DrawImage {
        rect: Rect,
        file_id: String,
        dark_backdrop: bool,
        flip_x: bool,
        flip_y: bool,
        opacity: f64,
        rotation_center: Option<Point>,
        angle: f64,
    },
    DrawImagePlaceholder {
        rect: Rect,
        fill: Color,
        edge: Color,
        stroke_width: f64,
        polyline: Vec<Point>,
        opacity: f64,
        rotation_center: Option<Point>,
        angle: f64,
    },
}

fn measure_line(line: &str, font_family: i32, font_size: f64, metrics: &TextMetrics) -> f64 {
    match &metrics.width {
        Some(f) => qmax(0.0, f(line, font_family, font_size)),
        None => 0.55 * font_size * brulion_util::strings::utf16_len(line) as f64,
    }
}

/// Emits the draw commands for one prepared element in scene coordinates
/// (`drawingrender.cpp` `paintElement`).
pub fn element_draw_commands(
    element: &Element,
    prepared: &Prepared,
    dark: bool,
    has_picture: bool,
    backdrop: bool,
    text_metrics: &TextMetrics,
) -> Vec<DrawCommand> {
    let mut out = Vec::new();
    let color = if dark { prepared.dark } else { prepared.light };
    let fill = if dark {
        prepared.fill_dark
    } else {
        prepared.fill_light
    };
    if element.r#type == ElementType::Freedraw {
        if let Some(fill_color) = fill
            && !prepared.area.is_empty()
        {
            out.push(DrawCommand::FillPath {
                path: prepared.area.clone(),
                color: fill_color,
                fill_rule: FillRule::EvenOdd,
                opacity: 1.0,
            });
        }
        if let Some(ink_color) = color
            && !prepared.ink.is_empty()
        {
            out.push(DrawCommand::FillPath {
                path: prepared.ink.clone(),
                color: ink_color,
                fill_rule: FillRule::Winding,
                opacity: 1.0,
            });
        }
        return out;
    }

    let opacity = f64::from(element.opacity.clamp(0, 100)) / 100.0;
    if let Some(fill_color) = fill {
        if !prepared.area.is_empty() {
            out.push(DrawCommand::FillPath {
                path: prepared.area.clone(),
                color: fill_color,
                fill_rule: FillRule::EvenOdd,
                opacity,
            });
        }
        if !prepared.hatch.is_empty() {
            out.push(DrawCommand::StrokeLines {
                lines: prepared.hatch.clone(),
                color: fill_color,
                width: qmax(0.05, prepared.hatch_width),
                opacity,
            });
        }
    }

    let stroke_color = color.unwrap_or(Color::rgb(0x1e, 0x1e, 0x1e));
    let width = qmax(0.05, element.width);
    if !prepared.outline.is_empty() {
        out.push(DrawCommand::StrokePath {
            path: prepared.outline.clone(),
            pen: StrokePen {
                color: stroke_color,
                width,
                cap: LineCap::Round,
                join: LineJoin::Round,
                dashes: dash_pattern(element),
            },
            opacity,
        });
    }
    for (i, head) in prepared.heads.iter().enumerate() {
        if prepared.head_filled.get(i).copied().unwrap_or(false) {
            out.push(DrawCommand::FillPath {
                path: head.clone(),
                color: stroke_color,
                fill_rule: FillRule::EvenOdd,
                opacity,
            });
        }
        out.push(DrawCommand::StrokePath {
            path: head.clone(),
            pen: StrokePen {
                color: stroke_color,
                width,
                cap: LineCap::Round,
                join: LineJoin::Round,
                dashes: Vec::new(),
            },
            opacity,
        });
    }

    let rotated = element.angle != 0.0 && element.angle.is_finite();
    let rotation_center = rotated.then(|| element.r#box.center());
    let angle = if rotated { element.angle } else { 0.0 };

    if element.r#type == ElementType::Text {
        for line in text_lines(element) {
            if line.text.is_empty() {
                continue;
            }
            let w = measure_line(
                &line.text,
                element.font_family,
                element.font_size,
                text_metrics,
            );
            let x = match element.text_align {
                TextAlign::Center => line.baseline.x - w / 2.0,
                TextAlign::Right => line.baseline.x - w,
                TextAlign::Left => line.baseline.x,
            };
            out.push(DrawCommand::DrawText {
                text: line.text,
                position: Point::new(x, line.baseline.y),
                font_family: element.font_family,
                font_size: element.font_size,
                color: stroke_color,
                opacity,
                rotation_center,
                angle,
            });
        }
    } else if element.r#type == ElementType::Image {
        if has_picture {
            out.push(DrawCommand::DrawImage {
                rect: element.r#box,
                file_id: element.file_id.clone(),
                dark_backdrop: backdrop && dark,
                flip_x: element.flip_x,
                flip_y: element.flip_y,
                opacity,
                rotation_center,
                angle,
            });
        } else {
            let grey = shown_color(IMAGE_PLACEHOLDER_FILL, dark, "")
                .unwrap_or(Color::rgb(0xe9, 0xec, 0xef));
            let edge = shown_color(IMAGE_PLACEHOLDER_EDGE, dark, "")
                .unwrap_or(Color::rgb(0xad, 0xb5, 0xbd));
            let stroke_width = qmax(0.5, qmin(element.r#box.w, element.r#box.h) / 40.0);
            let r = element.r#box.adjusted(
                element.r#box.w * 0.25,
                element.r#box.h * 0.3,
                -element.r#box.w * 0.25,
                -element.r#box.h * 0.3,
            );
            let polyline = vec![
                Point::new(r.left(), r.bottom()),
                Point::new(r.left() + r.w * 0.4, r.top()),
                Point::new(r.left() + r.w * 0.65, r.center().y),
                Point::new(r.left() + r.w * 0.8, r.top() + r.h * 0.3),
                Point::new(r.right(), r.bottom()),
                Point::new(r.left(), r.bottom()),
            ];
            out.push(DrawCommand::DrawImagePlaceholder {
                rect: element.r#box,
                fill: grey,
                edge,
                stroke_width,
                polyline,
                opacity,
                rotation_center,
                angle,
            });
        }
    }

    out
}

/// One visible element in a [`DrawingRenderPlan`].
#[derive(Debug, Clone, PartialEq)]
pub struct ElementRenderItem {
    pub index: usize,
    pub key: String,
    pub bounds: Rect,
    pub commands: Vec<DrawCommand>,
}

/// Complete backend-agnostic render plan for a drawing preview (`drawingrender.cpp`
/// `renderDrawing`).
#[derive(Debug, Clone, PartialEq)]
pub struct DrawingRenderPlan {
    pub pixels: (u32, u32),
    pub scene_to_image: Affine2D,
    pub visible: Rect,
    pub backdrop_decode_size: Option<(String, (u32, u32))>,
    pub paper: PaperPlan,
    pub elements: Vec<ElementRenderItem>,
    pub total_hatch_lines: usize,
}

/// Prepares the render plan for fitting `drawing` (or `frame` when non-empty) into `pixels`
/// (`drawingrender.cpp` `renderDrawing`). Returns `None` when `pixels` is empty.
pub fn plan_drawing_render(
    drawing: &Drawing,
    pixels: (u32, u32),
    dark: bool,
    frame: Option<Rect>,
    available_pictures: &HashSet<String>,
    text_metrics: &TextMetrics,
) -> Option<DrawingRenderPlan> {
    if pixels.0 == 0 || pixels.1 == 0 {
        return None;
    }
    let picture = frame
        .filter(|r| !r.is_empty())
        .unwrap_or_else(|| picture_rect(drawing));
    let (pw, ph) = (f64::from(pixels.0), f64::from(pixels.1));
    let k = qmin(pw / picture.w, ph / picture.h);
    let mut scene_to_image = Affine2D::identity();
    scene_to_image.translate((pw - picture.w * k) / 2.0, (ph - picture.h * k) / 2.0);
    scene_to_image.scale(k, k);
    scene_to_image.translate(-picture.left(), -picture.top());

    let paper = paper_plan(drawing, dark, &scene_to_image, Size::new(pw, ph), 1.0);
    let visible = picture.adjusted(-1.0, -1.0, 1.0, 1.0);
    let backdrop = backdrop_index(drawing);
    let backdrop_decode_size = backdrop.map(|idx| {
        let b = &drawing.strokes[idx];
        let w = ((b.r#box.w * k * 2.0).round() as i64).max(16) as u32;
        let h = ((b.r#box.h * k * 2.0).round() as i64).max(16) as u32;
        (b.file_id.clone(), (w, h))
    });

    let mut hatch_budget = DRAWING_HATCH_LINES;
    let mut total_hatch_lines = 0usize;
    let mut elements = Vec::new();
    for (i, stroke) in drawing.strokes.iter().enumerate() {
        let prepared = prepare(stroke, MAX_HATCH_LINES.min(hatch_budget));
        let used = prepared.hatch.len();
        hatch_budget = hatch_budget.saturating_sub(used);
        total_hatch_lines += used;
        if !prepared.bounds.intersects(&visible) {
            continue;
        }
        let has_picture = stroke.r#type == ElementType::Image
            && (available_pictures.contains(&stroke.file_id)
                || !safe_data_url(&drawing.files, &stroke.file_id).is_empty());
        let commands = element_draw_commands(
            stroke,
            &prepared,
            dark,
            has_picture,
            Some(i) == backdrop,
            text_metrics,
        );
        elements.push(ElementRenderItem {
            index: i,
            key: prepared.key,
            bounds: prepared.bounds,
            commands,
        });
    }

    Some(DrawingRenderPlan {
        pixels,
        scene_to_image,
        visible,
        backdrop_decode_size,
        paper,
        elements,
        total_hatch_lines,
    })
}

struct DarkTables {
    m: [[f64; 256]; 9],
}

fn dark_tables() -> &'static DarkTables {
    static TABLES: OnceLock<DarkTables> = OnceLock::new();
    TABLES.get_or_init(|| {
        let matrix = dark_hue_matrix();
        let mut m = [[0.0f64; 256]; 9];
        for v in 0..256 {
            let inverted = f64::from(dark_invert_channel(v as i32)) / 255.0;
            for (row, &factor) in m.iter_mut().zip(&matrix) {
                row[v] = inverted * factor;
            }
        }
        DarkTables { m }
    })
}

/// Applies Excalidraw's dark-mode filter (`invert(93%) hue-rotate(180deg)`) to straight RGBA8
/// pixels, keeping alpha unchanged. Every pixel equals [`brulion_drawing::palette::dark_rgba`].
pub fn dark_straight_rgba(rgba: &[u8]) -> Vec<u8> {
    let t = dark_tables();
    let channel = |v: f64| (v.clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8;
    let mut out = vec![0u8; rgba.len()];
    for (src, dst) in rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(out.as_chunks_mut::<4>().0.iter_mut())
    {
        let (r, g, b) = (
            usize::from(src[0]),
            usize::from(src[1]),
            usize::from(src[2]),
        );
        dst[0] = channel(t.m[0][r] + t.m[1][g] + t.m[2][b]);
        dst[1] = channel(t.m[3][r] + t.m[4][g] + t.m[5][b]);
        dst[2] = channel(t.m[6][r] + t.m[7][g] + t.m[8][b]);
        dst[3] = src[3];
    }
    out
}

/// Excalidraw's dark filter on premultiplied RGBA8 [`Pixels`], keeping alpha (`drawingrender.h`
/// `darkImage`). Returns null [`Pixels`] for null input.
pub fn dark_image(light: &Pixels) -> Pixels {
    if light.is_null() {
        return Pixels::default();
    }
    let straight = straight_rgba(light);
    let mapped = dark_straight_rgba(&straight);
    from_straight_rgba(light.width, light.height, mapped)
}
