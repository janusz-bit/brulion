//! The model (`drawing/drawing.h`): the Excalidraw elements Brulion draws and the drawing that
//! holds them, the names of their kinds and styles, and the helpers every layer uses.

use brulion_qtjson::{Object, Value};

use crate::geom::{Point, Rect};
pub use crate::palette::{PaperTheme, Tool};
pub use crate::stroke::StrokePoint;

/// The kinds of Excalidraw elements Brulion draws and edits (`type`: "freedraw", "rectangle",
/// "ellipse", "diamond", "line", "arrow", "text", "image"). Others stay in [`Drawing::foreign`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ElementType {
    #[default]
    Freedraw,
    Rectangle,
    Ellipse,
    Diamond,
    Line,
    Arrow,
    Text,
    Image,
}

/// `fillStyle`: "solid", "hachure", "cross-hatch", "zigzag" (drawn as hachure).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FillStyle {
    #[default]
    Solid,
    Hachure,
    CrossHatch,
    Zigzag,
}

/// `strokeStyle`: "solid", "dashed", "dotted".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StrokeStyle {
    #[default]
    Solid,
    Dashed,
    Dotted,
}

/// `startArrowhead` / `endArrowhead`; `Other`: any other value, kept as read, drawn as an arrow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Arrowhead {
    #[default]
    None,
    Arrow,
    Triangle,
    TriangleOutline,
    Bar,
    Dot,
    Circle,
    CircleOutline,
    Diamond,
    DiamondOutline,
    Other,
}

/// Text's `textAlign`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// Text's `verticalAlign`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VerticalAlign {
    #[default]
    Top,
    Middle,
    Bottom,
}

/// One element of the scene Brulion draws — an Excalidraw element (the C++'s `Stroke`, also
/// called `Element`). The fields are the C++'s; see `drawing/drawing.h` for each.
#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    pub r#type: ElementType,
    pub id: String,
    /// Freedraw, Line, Arrow: the points in scene coordinates.
    pub points: Vec<StrokePoint>,
    /// Rectangle, Ellipse, Diamond, Text, Image: x, y, width, height (never negative).
    pub r#box: Rect,
    /// Radians, clockwise about the element's centre.
    pub angle: f64,
    pub color: String,
    pub fill: String,
    pub fill_style: FillStyle,
    pub width: f64,
    pub stroke_style: StrokeStyle,
    pub roughness: i32,
    pub opacity: i32,
    /// 0 sharp corners (null), else its `type` (1, 2, 3).
    pub roundness: i32,
    pub locked: bool,
    /// `groupIds`, innermost first.
    pub group_ids: Vec<String>,
    /// `boundElements[].id`.
    pub bound_ids: Vec<String>,
    pub simulate_pressure: bool,
    pub tool: Tool,
    pub start_arrowhead: Arrowhead,
    pub end_arrowhead: Arrowhead,
    pub elbowed: bool,
    pub polygon: bool,
    pub start_bound: String,
    pub end_bound: String,
    pub text: String,
    pub original_text: String,
    pub font_size: f64,
    pub font_family: i32,
    pub text_align: TextAlign,
    pub vertical_align: VerticalAlign,
    pub line_height: f64,
    pub container_id: String,
    pub auto_resize: bool,
    pub file_id: String,
    pub flip_x: bool,
    pub flip_y: bool,
    pub seed: i32,
    pub version: i32,
    pub version_nonce: i32,
    /// Milliseconds since the epoch of the last change.
    pub updated: i64,
    /// The element as it was read (empty for one made in Brulion).
    pub element: Object,
}

/// The C++'s first name of an element.
pub type Stroke = Element;

impl Default for Element {
    fn default() -> Self {
        Element {
            r#type: ElementType::Freedraw,
            id: String::new(),
            points: Vec::new(),
            r#box: Rect::default(),
            angle: 0.0,
            color: "#1f2430".into(),
            fill: "transparent".into(),
            fill_style: FillStyle::Solid,
            width: 1.0,
            stroke_style: StrokeStyle::Solid,
            roughness: 0,
            opacity: 100,
            roundness: 0,
            locked: false,
            group_ids: Vec::new(),
            bound_ids: Vec::new(),
            simulate_pressure: true,
            tool: Tool::Pen,
            start_arrowhead: Arrowhead::None,
            end_arrowhead: Arrowhead::None,
            elbowed: false,
            polygon: false,
            start_bound: String::new(),
            end_bound: String::new(),
            text: String::new(),
            original_text: String::new(),
            font_size: 20.0,
            font_family: 2,
            text_align: TextAlign::Left,
            vertical_align: VerticalAlign::Top,
            line_height: 1.25,
            container_id: String::new(),
            auto_resize: true,
            file_id: String::new(),
            flip_x: false,
            flip_y: false,
            seed: 1,
            version: 1,
            version_nonce: 0,
            updated: 0,
            element: Object::new(),
        }
    }
}

/// Rectangle, Ellipse or Diamond: a shape that may hold a label.
pub fn is_shape(t: ElementType) -> bool {
    matches!(
        t,
        ElementType::Rectangle | ElementType::Ellipse | ElementType::Diamond
    )
}

/// Line or Arrow.
pub fn is_linear(t: ElementType) -> bool {
    matches!(t, ElementType::Line | ElementType::Arrow)
}

/// Freedraw, Line or Arrow: the element is its points.
pub fn has_points(t: ElementType) -> bool {
    t == ElementType::Freedraw || is_linear(t)
}

/// The element type's name in the scene.
pub fn element_type_name(t: ElementType) -> &'static str {
    match t {
        ElementType::Freedraw => "freedraw",
        ElementType::Rectangle => "rectangle",
        ElementType::Ellipse => "ellipse",
        ElementType::Diamond => "diamond",
        ElementType::Line => "line",
        ElementType::Arrow => "arrow",
        ElementType::Text => "text",
        ElementType::Image => "image",
    }
}

/// The element type of a name (`None`: none Brulion draws).
pub fn element_type_from_name(name: &str) -> Option<ElementType> {
    use ElementType::*;
    [
        Freedraw, Rectangle, Ellipse, Diamond, Line, Arrow, Text, Image,
    ]
    .into_iter()
    .find(|t| element_type_name(*t) == name)
}

/// The paper's pattern (appState `brulionBackground`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Background {
    #[default]
    Plain,
    Lines,
    Grid,
}

/// Distance between the lines of [`Background::Lines`], between the grid's lines.
pub const LINE_SPACING: f64 = 32.0;
pub const GRID_SPACING: f64 = 24.0;
/// How far from the scene's origin an element Brulion edits may reach (either axis).
pub const COORDINATE_LIMIT: f64 = 1e6;
pub use crate::palette::{DEFAULT_PAPER, RULE_COLOR};

/// A drawing: its elements in drawing order (the first at the bottom), and what the scene has
/// besides them.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawing {
    pub strokes: Vec<Element>,
    /// Elements Brulion does not draw, kept as read.
    pub foreign: Vec<Value>,
    pub app_state: Object,
    pub files: Object,
    /// Other top-level keys of the scene, as read.
    pub scene: Object,
    pub background: Background,
    pub paper: String,
    pub theme: PaperTheme,
}

impl Default for Drawing {
    fn default() -> Self {
        Drawing {
            strokes: Vec::new(),
            foreign: Vec::new(),
            app_state: Object::new(),
            files: Object::new(),
            scene: Object::new(),
            background: Background::Plain,
            paper: DEFAULT_PAPER.into(),
            theme: PaperTheme::Auto,
        }
    }
}

/// The area an element covers (geometry's `element_bounds`).
pub fn stroke_bounds(stroke: &Element) -> Rect {
    crate::geometry::element_bounds(stroke)
}

/// The area every element covers (an empty rect for a drawing without elements).
pub fn bounds(drawing: &Drawing) -> Rect {
    let mut out = Rect::default();
    for s in &drawing.strokes {
        let b = crate::geometry::element_bounds(s);
        if !b.is_null() {
            out.unite(&b);
        }
    }
    out
}

/// Brulion can edit the drawing: it holds only elements it draws itself.
pub fn editable(drawing: &Drawing) -> bool {
    drawing.foreign.is_empty()
}

/// The stroke's points as the scene stores them: coordinates to two decimals, pressures to three
/// (0–1), points that are not finite left out.
pub fn normalize_stroke(stroke: &mut Element) {
    stroke.points = stroke
        .points
        .iter()
        .filter(|p| p.x.is_finite() && p.y.is_finite())
        .map(|p| {
            let pressure = if p.pressure.is_finite() {
                qclamp(p.pressure, 0.0, 1.0)
            } else {
                0.5
            };
            StrokePoint {
                x: (p.x * 100.0).round() / 100.0,
                y: (p.y * 100.0).round() / 100.0,
                pressure: (pressure * 1000.0).round() / 1000.0,
            }
        })
        .collect();
}

/// Why `read_drawing` found no drawing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReadError {
    #[default]
    None,
    /// No embedded scene: a picture, not a drawing.
    NoScene,
    /// A scene that cannot be read.
    Corrupt,
}

/// The background's name ("plain", "lines", "grid").
pub fn background_name(b: Background) -> &'static str {
    match b {
        Background::Lines => "lines",
        Background::Grid => "grid",
        Background::Plain => "plain",
    }
}

/// A background by name (unknown: Plain).
pub fn background_from_name(name: &str) -> Background {
    match name {
        "lines" => Background::Lines,
        "grid" => Background::Grid,
        _ => Background::Plain,
    }
}

/// The theme's name ("auto", "light", "dark").
pub fn paper_theme_name(t: PaperTheme) -> &'static str {
    match t {
        PaperTheme::Light => "light",
        PaperTheme::Dark => "dark",
        PaperTheme::Auto => "auto",
    }
}

/// A theme by name (unknown or empty: Auto).
pub fn paper_theme_from_name(name: &str) -> PaperTheme {
    match name {
        "light" => PaperTheme::Light,
        "dark" => PaperTheme::Dark,
        _ => PaperTheme::Auto,
    }
}

/// The drawing in a file's bytes: an SVG with an embedded scene, a `.excalidraw` file or an
/// Obsidian Excalidraw plugin file.
pub fn read_drawing(bytes: &[u8]) -> Result<Drawing, ReadError> {
    crate::drawingfile::read_drawing_file(bytes).map(|f| f.drawing)
}

// ---- helpers shared by the layers (the C++'s file-local ones) ----

/// `std::clamp(v, lo, hi)` as C++ computes it (never panics: NaN stays NaN).
pub fn qclamp(v: f64, lo: f64, hi: f64) -> f64 {
    if v < lo {
        lo
    } else if hi < v {
        hi
    } else {
        v
    }
}

/// A coordinate rounded to two decimals as the scene stores it.
pub fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

pub fn round2p(p: Point) -> Point {
    Point::new(round2(p.x), round2(p.y))
}

/// JavaScript's `Math.round` (halves up).
pub fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// A point of a stroke as a point.
pub fn point_of(p: &StrokePoint) -> Point {
    Point::new(p.x, p.y)
}

/// The number of UTF-16 code units of a text (`QString::size()`).
pub fn utf16_len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// `QString::trimmed()`: Unicode white space off both ends.
pub fn qt_trimmed(text: &str) -> &str {
    text.trim_matches(char::is_whitespace)
}
