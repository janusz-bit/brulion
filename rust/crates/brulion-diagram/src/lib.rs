//! Mermaid diagrams — the port of the C++ core module `diagram` (`src/core/diagram`;
//! docs/SYNTAX.md §11 "Mermaid diagrams"): a ```` ```mermaid ```` block's source drawn by Brulion's
//! own parser and layout — no script engine, nothing from a note is ever executed, links and
//! callbacks (`click`, `href`) are dropped. Notes come from sync and imports: every input is
//! bounded ([`limits`]) and malformed input gives an [`Error`] with its line, never a crash.
//!
//! Types drawn: flowcharts (`graph`, `flowchart`), sequence diagrams (`sequenceDiagram`) and pie
//! charts (`pie`). The other Mermaid types are recognised ([`Kind::Unsupported`], their
//! `type_name`): the app shows their source with a note.
//!
//! [`render`] parses and lays out the source into a [`Scene`]: primitives in painting order —
//! paths (move/line/cubic/close, filled and/or stroked, solid, dotted or thick; arrowheads are
//! filled paths of their own) and text (lines in a box, aligned, sized, bold, with an optional
//! background). Each colour is a [`Role`] (the theme's: [`Palette`]) or an explicit colour from
//! the diagram's `style`/`classDef` (validated "#rrggbb[aa]"). The app paints the scene in its
//! theme's colours; the export writes it as SVG ([`svg::to_svg`]).
//!
//! Text sizes come from the caller ([`Metrics::measure`]); [`approximate_metrics`] is a
//! deterministic estimate (no fonts) for the export and the tests.
//!
//! # Where it matches Qt on purpose
//!
//! The scene and its SVG are the C++'s to the byte (the differential test `tests/qt_oracle.rs`
//! compares the SVG of every test source and of generated ones with what the C++ module wrote):
//!
//! * text is cut and counted in UTF-16 units where the C++ counts them (label and source limits,
//!   an error's excerpt), and `QChar`'s tests look at one UTF-16 unit (a character above U+FFFF
//!   is no letter, digit or identifier character);
//! * the patterns were PCRE2's without Unicode properties: `\s`, `\w`, `\b` are ASCII; the two
//!   with lookarounds (a markdown string's `*` marks) are matched by hand;
//! * numbers are written as `QString::number` writes them (`'f'` and `'g'` with ties away from
//!   zero, trailing zeros of `'g'` dropped), read as `QString::toDouble`/`toInt` read them
//!   (`inf` and `nan` taken, an overflow or underflow refused);
//! * letters' categories come from Unicode 16 (`unicode-general-category`), Qt's from its own
//!   tables: only characters assigned since could differ.
//!
//! # Differences
//!
//! * The source is UTF-8 (`&str`): a lone surrogate, which only a `QString` can hold, arrives as
//!   U+FFFD.
//! * The seeded random charts of the layout test are drawn by another generator than the C++
//!   test's `QRandomGenerator` (charts of the same kind; the checks are the same).

#![forbid(unsafe_code)]

mod common;
mod extended;
mod flowchart;
mod layered;
mod palette;
mod pie;
pub(crate) mod qt;
mod sequence;
pub mod svg;
#[cfg(test)]
mod tests;

pub use palette::{ThemeColors, color_of, dark_palette, light_palette, themed_palette};

/// Bounds on what a diagram may hold (sources come from anywhere): beyond them [`render`] returns
/// [`ErrorCode::TooLarge`] at once.
pub mod limits {
    /// UTF-16 code units of the source.
    pub const MAX_SOURCE_BYTES: usize = 100 * 1024;
    /// Flowchart nodes.
    pub const MAX_NODES: usize = 1000;
    /// Flowchart links (each pair of a chain).
    pub const MAX_EDGES: usize = 3000;
    /// Flowchart subgraphs.
    pub const MAX_CLUSTERS: usize = 200;
    /// Subgraphs / sequence blocks inside each other.
    pub const MAX_NESTING: usize = 16;
    /// Sequence participants.
    pub const MAX_PARTICIPANTS: usize = 300;
    /// Sequence messages and notes.
    pub const MAX_MESSAGES: usize = 500;
    /// Sequence events of any kind (blocks, activations…).
    pub const MAX_STATEMENTS: usize = 2000;
    /// Pie slices.
    pub const MAX_SLICES: usize = 64;
    /// Flowchart nodes plus the layout's bends.
    pub const MAX_LAYOUT_NODES: usize = 30000;
    /// The scene's width and height (px at fontSize).
    pub const MAX_SCENE_EXTENT: f64 = 50000.0;
    /// Characters (UTF-16 units) of one label (longer: cut, "…").
    pub const MAX_LABEL_LENGTH: usize = 1000;
    /// Lines of one label after wrapping.
    pub const MAX_LABEL_LINES: usize = 40;
}

/// A point (`QPointF`).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct PointF {
    pub x: f64,
    pub y: f64,
}

impl PointF {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

impl std::ops::Add for PointF {
    type Output = PointF;
    fn add(self, o: PointF) -> PointF {
        PointF::new(self.x + o.x, self.y + o.y)
    }
}

impl std::ops::Sub for PointF {
    type Output = PointF;
    fn sub(self, o: PointF) -> PointF {
        PointF::new(self.x - o.x, self.y - o.y)
    }
}

impl std::ops::Mul<f64> for PointF {
    type Output = PointF;
    fn mul(self, f: f64) -> PointF {
        PointF::new(self.x * f, self.y * f)
    }
}

impl std::ops::Div<f64> for PointF {
    type Output = PointF;
    fn div(self, f: f64) -> PointF {
        PointF::new(self.x / f, self.y / f)
    }
}

impl std::ops::Neg for PointF {
    type Output = PointF;
    fn neg(self) -> PointF {
        PointF::new(-self.x, -self.y)
    }
}

impl std::ops::AddAssign for PointF {
    fn add_assign(&mut self, o: PointF) {
        self.x += o.x;
        self.y += o.y;
    }
}

/// A size (`QSizeF`).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct SizeF {
    pub width: f64,
    pub height: f64,
}

impl SizeF {
    pub const fn new(width: f64, height: f64) -> Self {
        Self { width, height }
    }
}

/// A rectangle (`QRectF`): its top left corner and size.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct RectF {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl RectF {
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn from_point_size(p: PointF, s: SizeF) -> Self {
        Self::new(p.x, p.y, s.width, s.height)
    }

    pub fn left(&self) -> f64 {
        self.x
    }

    pub fn top(&self) -> f64 {
        self.y
    }

    pub fn right(&self) -> f64 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.height
    }

    pub fn center(&self) -> PointF {
        PointF::new(self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    pub fn top_left(&self) -> PointF {
        PointF::new(self.left(), self.top())
    }

    pub fn top_right(&self) -> PointF {
        PointF::new(self.right(), self.top())
    }

    pub fn bottom_right(&self) -> PointF {
        PointF::new(self.right(), self.bottom())
    }

    pub fn bottom_left(&self) -> PointF {
        PointF::new(self.left(), self.bottom())
    }

    pub fn translate(&mut self, d: PointF) {
        self.x += d.x;
        self.y += d.y;
    }
}

/// What a source is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Kind {
    Flowchart,
    Sequence,
    Pie,
    /// A type drawn only by [`render_extended`] (`classDiagram`, `gantt`, `gitGraph`, …;
    /// `type_name` says which).
    Extended,
    /// A Mermaid type Brulion does not draw yet (`type_name` says which).
    Unsupported,
    /// No Mermaid header: empty, or not a diagram type.
    #[default]
    Unknown,
}

/// The size of one line of text at a pixel size, bold or not.
pub type Measure = Box<dyn Fn(&str, f64, bool) -> SizeF>;

/// How text is measured: the size of one line of text at a pixel size, bold or not; `font_size`
/// is the diagram's base size (labels; edge labels and notes use it too, titles 1.25×).
pub struct Metrics {
    pub measure: Measure,
    pub font_size: f64,
}

impl std::fmt::Debug for Metrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Metrics {{ font_size: {} }}", self.font_size)
    }
}

/// Where a colour of the scene comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Role(pub u8);

#[allow(non_upper_case_globals)]
impl Role {
    /// Not painted (no fill / no stroke).
    pub const None: Role = Role(0);
    pub const Background: Role = Role(1);
    pub const Title: Role = Role(2);
    pub const NodeFill: Role = Role(3);
    pub const NodeStroke: Role = Role(4);
    pub const NodeText: Role = Role(5);
    pub const Line: Role = Role(6);
    pub const LineText: Role = Role(7);
    pub const LabelBackground: Role = Role(8);
    pub const ClusterFill: Role = Role(9);
    pub const ClusterStroke: Role = Role(10);
    pub const ClusterText: Role = Role(11);
    pub const NoteFill: Role = Role(12);
    pub const NoteStroke: Role = Role(13);
    pub const NoteText: Role = Role(14);
    pub const ActorFill: Role = Role(15);
    pub const ActorStroke: Role = Role(16);
    pub const ActorText: Role = Role(17);
    pub const Lifeline: Role = Role(18);
    pub const ActivationFill: Role = Role(19);
    pub const ActivationStroke: Role = Role(20);
    pub const FrameStroke: Role = Role(21);
    pub const FrameText: Role = Role(22);
    pub const FrameLabelFill: Role = Role(23);
    pub const NumberFill: Role = Role(24);
    pub const NumberText: Role = Role(25);
    pub const SliceStroke: Role = Role(26);
    pub const SliceText: Role = Role(27);
    pub const LegendText: Role = Role(28);
    /// Pie slices: Slice0 + (n % SLICE_COUNT).
    pub const Slice0: Role = Role(29);
    pub const LastSlice: Role = Role(29 + 11);
    /// Chart series: lines and the outline of bars (Series0 + (n % SLICE_COUNT)).
    pub const Series0: Role = Role(41);
    pub const LastSeries: Role = Role(41 + 11);
    /// Chart grid lines.
    pub const Grid: Role = Role(53);
}

/// The number of roles.
pub const ROLE_COUNT: usize = 54;
/// The number of slice (and series) colours.
pub const SLICE_COUNT: usize = 12;

/// Pie slice `n`'s role.
pub fn slice_role(n: i32) -> Role {
    let k = SLICE_COUNT as i32;
    Role(Role::Slice0.0 + ((n % k + k) % k) as u8)
}

/// Chart series `n`'s role.
pub fn series_role(n: i32) -> Role {
    let k = SLICE_COUNT as i32;
    Role(Role::Series0.0 + ((n % k + k) % k) as u8)
}

/// A colour: `color` ("#rrggbb" or "#rrggbbaa", validated) when set, else the palette's `role`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Paint {
    pub role: Role,
    pub color: String,
}

impl Paint {
    pub fn role(role: Role) -> Self {
        Self {
            role,
            color: String::new(),
        }
    }

    pub fn is_none(&self) -> bool {
        self.role == Role::None && self.color.is_empty()
    }
}

/// One step of a path (absolute coordinates). Cubic: `c1`, `c2` the control points, `p` the end.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct PathOp {
    pub kind: PathOpKind,
    pub p: PointF,
    pub c1: PointF,
    pub c2: PointF,
}

/// The kind of a path step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PathOpKind {
    #[default]
    Move,
    Line,
    Cubic,
    Close,
}

impl PathOp {
    pub fn move_to(p: PointF) -> Self {
        Self {
            kind: PathOpKind::Move,
            p,
            ..Self::default()
        }
    }

    pub fn line_to(p: PointF) -> Self {
        Self {
            kind: PathOpKind::Line,
            p,
            ..Self::default()
        }
    }

    pub fn cubic_to(c1: PointF, c2: PointF, p: PointF) -> Self {
        Self {
            kind: PathOpKind::Cubic,
            p,
            c1,
            c2,
        }
    }

    pub fn close() -> Self {
        Self {
            kind: PathOpKind::Close,
            ..Self::default()
        }
    }
}

/// How a line is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Dash {
    #[default]
    Solid,
    Dotted,
    Dashed,
}

/// Where text sits in its box (`Qt::Alignment`'s horizontal flags).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Align {
    Left,
    #[default]
    HCenter,
    Right,
}

/// What an item draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ItemKind {
    #[default]
    Path,
    Text,
}

/// A primitive of the scene, painted in list order.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub kind: ItemKind,
    // Path
    pub path: Vec<PathOp>,
    /// None: not filled.
    pub fill: Paint,
    /// None: not stroked.
    pub stroke: Paint,
    pub stroke_width: f64,
    pub dash: Dash,
    // Text: `lines` stacked in `rect` (vertically centred, each `line_height` high), aligned in it.
    pub rect: RectF,
    pub lines: Vec<String>,
    pub align: Align,
    pub font_size: f64,
    pub line_height: f64,
    pub bold: bool,
    /// The text's colour.
    pub color: Paint,
    /// Painted as `rect` behind the text (None: nothing).
    pub background: Paint,
}

impl Default for Item {
    fn default() -> Self {
        Self {
            kind: ItemKind::Path,
            path: Vec::new(),
            fill: Paint::default(),
            stroke: Paint::default(),
            stroke_width: 1.0,
            dash: Dash::Solid,
            rect: RectF::default(),
            lines: Vec::new(),
            align: Align::HCenter,
            font_size: 14.0,
            line_height: 17.5,
            bold: false,
            color: Paint::default(),
            background: Paint::default(),
        }
    }
}

/// A laid-out diagram: its items within (0, 0) – `size`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Scene {
    pub size: SizeF,
    pub items: Vec<Item>,
    /// The diagram's title (front matter, `title`), for the SVG's <title>.
    pub title: String,
}

/// The colours of the roles ("#rrggbb" or "#rrggbbaa").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Palette {
    pub colors: Vec<String>,
}

impl Default for Palette {
    fn default() -> Self {
        Self {
            colors: vec![String::new(); ROLE_COUNT],
        }
    }
}

impl std::ops::Index<Role> for Palette {
    type Output = String;
    fn index(&self, r: Role) -> &String {
        &self.colors[usize::from(r.0)]
    }
}

impl std::ops::IndexMut<Role> for Palette {
    fn index_mut(&mut self, r: Role) -> &mut String {
        &mut self.colors[usize::from(r.0)]
    }
}

/// Why a source could not be drawn. The app translates the code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ErrorCode {
    /// No diagram text.
    Empty,
    /// The first statement names no diagram type.
    UnknownType,
    /// A Mermaid type Brulion does not draw (`type_name`).
    Unsupported,
    /// A statement Brulion cannot read (`detail`: its text, cut).
    #[default]
    Syntax,
    /// A quote or bracket not closed on its line.
    UnterminatedText,
    /// `end` without a subgraph or block.
    UnexpectedEnd,
    /// A subgraph or block without its `end` (line: where it starts).
    UnclosedBlock,
    /// Pie: a value that is no number.
    InvalidValue,
    /// Pie: no slice with a value above zero.
    NoData,
    /// Beyond limits (`detail`: what).
    TooLarge,
}

/// Why a source could not be drawn, and where.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Error {
    pub code: ErrorCode,
    /// 1-based line of the source (0: the whole diagram).
    pub line: i32,
    pub detail: String,
}

/// What [`render`] made of a source.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct DiagramResult {
    pub kind: Kind,
    pub type_name: String,
    pub scene: Scene,
    /// Set: nothing to draw (the scene is empty).
    pub error: Option<Error>,
}

impl DiagramResult {
    pub fn ok(&self) -> bool {
        self.error.is_none()
    }
}

pub use common::{approximate_metrics, detect_kind, parse_css_color, render};
pub use extended::render_extended;
