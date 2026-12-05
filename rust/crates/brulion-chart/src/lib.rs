//! Charts in notes — the port of the C++ core module `chart` (`src/core/chart`; docs/SYNTAX.md
//! §9 "Charts"): a ```` ```chart ```` block names its data — a table of the page (with formulas:
//! their results), a ```` ```calc ```` block or a query's results — and how to draw it (bar, line
//! or pie; which columns). Brulion's own code reads and draws it: no script engine, nothing from a
//! note is executed. Notes come from sync and imports: every input is bounded ([`limits`]), values
//! that are no finite numbers are gaps, labels are cut, and a malformed chart gives an [`Error`]
//! with its line, never a panic.
//!
//! ````text
//! ```chart
//! type: bar              // bar | line | pie   (typ: słupkowy | liniowy | kołowy)
//! table: above           // the table above (default) | 2 = the page's second table
//! x: Miesiąc             // the labels' column (default: the first)
//! y: Przychód, Koszt     // the values' columns (default: the columns of numbers)
//! title: Budżet 2026
//! ```
//! ````
//!
//! | Function (C++) | Does |
//! |---|---|
//! | [`parse_spec`] (`parseSpec`) | reads the block into a [`Spec`] |
//! | [`page_sources`] (`pageSources`), [`resolve_data`] (`resolveData`) | the numbers from the page ([`PageSources`]: its tables and calc blocks, a query runner) |
//! | [`layout_chart`] (`layoutChart`) | a `brulion_diagram::Scene` (paths and text in theme roles; the app paints it, the export writes it with `brulion_diagram::svg::to_svg`) |
//! | [`describe_chart`] (`describeChart`) | the text alternative (screen readers, the export) |
//! | [`render`] | all three in one |
//!
//! Messages are English source texts given to a [`Translate`] function (the app's translator,
//! context "ChartMessages"; [`english`] keeps them), with Qt's `%1` markers (`brulion_qt::arg`).
//!
//! # Where it matches Qt on purpose
//!
//! The data, the scene and the text alternative are the C++'s (the differential test
//! `tests/qt_oracle.rs` compares the spec, data, description and the scene's SVG of generated
//! charts with the C++ module's):
//!
//! * lengths and cuts are in UTF-16 units where the C++ counts a `QString` (the spec's 10 K
//!   limit, labels' 200, excerpts, the description's bound); a cut never splits a surrogate pair
//!   where the C++ avoids it (`cutAt`);
//! * `QString::simplified`/`trimmed`/`toInt`/`arg` are `brulion-qt`'s; numbers are read and
//!   written by `brulion-calc` (`parseLocaleNumber`, `formatNumber`); `<br>` is matched with
//!   PCRE2's ASCII `\s`;
//! * the layout's arithmetic is the C++'s operation for operation (the same `libm` calls), so
//!   coordinates are equal to the last bit.
//!
//! # Differences
//!
//! * Text is UTF-8 (R5); a lone surrogate cannot reach Rust.
//! * Lines are `usize` (0-based page lines, 1-based block lines); `Spec::source_index` is a
//!   `usize`; the callbacks of [`PageSources`] are boxed closures.
//! * Messages go through a [`Translate`] function instead of `QCoreApplication`'s translator; the
//!   first letter of a message without a line is upper-cased by its simple mapping when that is
//!   one character (`QChar::toUpper` of the first UTF-16 unit).
//! * Found while porting, kept as the C++ has it: an elided label's search measures prefixes cut
//!   in UTF-16 units, so one may end in half a surrogate pair. The C++ measures that half paired
//!   with the "…" after it (an arbitrary code point); here the prefix is measured with U+FFFD in
//!   its place and no "…" — the same width with `approximate_metrics` for emoji (and for every
//!   character whose made-up partner is no wide or non-spacing one). And the description cut at
//!   its bound keeps a lone high surrogate when the cut splits a pair: here U+FFFD, what the
//!   bridge makes of it.

#![forbid(unsafe_code)]
// `!(a > b)` is the C++'s NaN-aware test, kept as written.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

mod data;
mod layout;
mod spec;

pub use data::{describe_chart, page_sources, resolve_data};
pub use layout::layout_chart;
pub use spec::{parse_spec, type_name};

use brulion_calc::{CalcLocale, Scope};
use brulion_diagram::{Metrics, Scene, approximate_metrics};

/// Bounds on what a chart may hold (notes come from anywhere).
pub mod limits {
    /// UTF-16 code units of the block.
    pub const MAX_SPEC_LENGTH: usize = 10 * 1024;
    /// Labels (table rows, calc lines, groups).
    pub const MAX_POINTS: usize = 400;
    /// Value columns.
    pub const MAX_SERIES: usize = 12;
    /// Pie slices.
    pub const MAX_SLICES: usize = 64;
    /// UTF-16 code units of a label (longer: cut, "…").
    pub const MAX_LABEL_LENGTH: usize = 200;
    /// Larger values are gaps.
    pub const MAX_MAGNITUDE: f64 = 1e15;
    /// The width a chart is laid out at, clamped.
    pub const MIN_WIDTH: f64 = 200.0;
    pub const MAX_WIDTH: f64 = 4000.0;
}

/// Translates an English source text (context "ChartMessages"); [`english`] keeps it.
pub type Translate<'a> = &'a dyn Fn(&'static str) -> String;

/// The English source text itself (no translator).
pub fn english(source: &'static str) -> String {
    source.to_owned()
}

/// The first `n` UTF-16 code units of `text`, one fewer where the cut would split a surrogate
/// pair (the C++'s `detail::cutAt`, i.e. `brulion_qt::left`).
pub(crate) fn cut_at(text: &str, n: usize) -> &str {
    brulion_qt::left(text, n)
}

/// How a chart is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Type {
    #[default]
    Bar,
    Line,
    Pie,
}

/// Where its numbers come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SourceKind {
    #[default]
    Table,
    Calc,
    Query,
}

/// Why a chart cannot be drawn ([`Error::code`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ErrorCode {
    /// A line that is no `key: value` (`detail`: its text, cut).
    Syntax,
    /// `detail`: the key.
    #[default]
    UnknownKey,
    /// `detail`: the value of `type:`.
    InvalidType,
    /// `table:` / `calc:` with something that names none (`detail`).
    InvalidSource,
    /// More than one of table / calc / query.
    SeveralSources,
    /// No such table on the page (`detail`: "" for "above", or its number).
    NoTable,
    /// No such calc block on the page.
    NoCalc,
    /// `detail`: the name.
    UnknownColumn,
    /// No column of numbers / no number at all.
    NoValues,
    /// A pie without a value above zero.
    NoPositiveValues,
    /// `detail`: "points", "series", "slices", "source".
    TooLarge,
    /// `detail`: the query's own (translated) message.
    QueryFailed,
    /// No query runner here (the export of a single file).
    QueryUnavailable,
    /// `query:` without a query.
    EmptyQuery,
}

/// Why a chart cannot be drawn. [`Error::message`] says it in the UI language.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Error {
    pub code: ErrorCode,
    /// 1-based line in the block (0: the whole chart).
    pub line: usize,
    pub detail: String,
}

/// A ```` ```chart ```` block read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Spec {
    pub chart_type: Type,
    pub source: SourceKind,
    /// Table / Calc: 0 = the last one above the chart, n >= 1 = the page's n-th.
    pub source_index: usize,
    /// Query: the query (the text of a ```` ```query ```` block, on one line).
    pub query: String,
    /// The labels' column ("" = the first).
    pub x: String,
    /// The values' columns (empty = every column of numbers).
    pub y: Vec<String>,
    pub title: String,
    /// Lines of `x:` / `y:` / the source (errors point at them).
    pub x_line: usize,
    pub y_line: usize,
    pub source_line: usize,
}

/// [`parse_spec`]'s result.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SpecResult {
    pub spec: Spec,
    pub error: Option<Error>,
}

/// One series of a chart: a value per point (NaN: a gap).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Series {
    pub name: String,
    pub values: Vec<f64>,
}

/// The numbers of a chart: one label per point, one value per series and point.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Data {
    pub labels: Vec<String>,
    pub series: Vec<Series>,
    /// The labels' column ("" when none).
    pub labels_name: String,
}

/// What a query gives a chart: a label and a number per group (or the query's error).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct QueryCounts {
    pub groups: Vec<(String, f64)>,
    /// Translated; set: the query failed.
    pub error: String,
}

/// A table of the page ([`PageSources::tables`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SourceTable {
    /// The 0-based page line of its header.
    pub line: usize,
    /// The table's Markdown (`brulion_calc::parse_table` reads it).
    pub text: String,
}

/// A calc block of the page ([`PageSources::calcs`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SourceCalc {
    /// The 0-based page line of its opening fence.
    pub line: usize,
    /// The block's lines between the fences.
    pub source: String,
}

/// Runs a query for [`PageSources::run_query`].
pub type QueryRunner = Box<dyn Fn(&str) -> QueryCounts>;

/// The data sources of a page. Lines are 0-based lines of the page.
pub struct PageSources {
    /// In page order.
    pub tables: Vec<SourceTable>,
    /// In page order.
    pub calcs: Vec<SourceCalc>,
    /// The chart block's first line ("above" = before it).
    pub chart_line: usize,
    pub locale: CalcLocale,
    /// The calc variables a table at a line sees (`page_scope`); `None`: those of the calc
    /// blocks above it.
    pub scope_at: Option<Box<dyn Fn(usize) -> Scope>>,
    /// Runs a query; `None`: [`ErrorCode::QueryUnavailable`].
    pub run_query: Option<QueryRunner>,
}

impl Default for PageSources {
    fn default() -> Self {
        Self {
            tables: Vec::new(),
            calcs: Vec::new(),
            chart_line: 0,
            locale: CalcLocale::Polish,
            scope_at: None,
            run_query: None,
        }
    }
}

impl std::fmt::Debug for PageSources {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PageSources")
            .field("tables", &self.tables)
            .field("calcs", &self.calcs)
            .field("chart_line", &self.chart_line)
            .field("locale", &self.locale)
            .field("scope_at", &self.scope_at.is_some())
            .field("run_query", &self.run_query.is_some())
            .finish()
    }
}

/// [`resolve_data`]'s result.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DataResult {
    pub data: Data,
    pub error: Option<Error>,
}

/// How a chart is laid out.
pub struct LayoutOptions<'a> {
    /// Clamped to `limits::MIN_WIDTH..=MAX_WIDTH` (640 when not finite).
    pub width: f64,
    pub metrics: Metrics,
    /// The axis' numbers.
    pub locale: CalcLocale,
    /// The scene's title when the chart has none ([`type_name`]).
    pub tr: Translate<'a>,
}

impl Default for LayoutOptions<'_> {
    fn default() -> Self {
        Self {
            width: 640.0,
            metrics: approximate_metrics(13.0),
            locale: CalcLocale::Polish,
            tr: &english,
        }
    }
}

impl std::fmt::Debug for LayoutOptions<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LayoutOptions")
            .field("width", &self.width)
            .field("metrics", &self.metrics)
            .field("locale", &self.locale)
            .finish()
    }
}

/// [`parse_spec`] + [`resolve_data`] + [`layout_chart`] in one: the scene, or the error.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChartResult {
    pub spec: Spec,
    pub data: Data,
    pub scene: Scene,
    pub error: Option<Error>,
}

impl ChartResult {
    pub fn ok(&self) -> bool {
        self.error.is_none()
    }
}

/// [`parse_spec`] + [`resolve_data`] + [`layout_chart`] (C++ `render`).
pub fn render(source: &str, page: &PageSources, options: &LayoutOptions<'_>) -> ChartResult {
    let SpecResult { spec, error } = parse_spec(source);
    let mut out = ChartResult {
        spec,
        error,
        ..ChartResult::default()
    };
    if out.error.is_some() {
        return out;
    }
    let DataResult { data, error } = resolve_data(&out.spec, page);
    if error.is_some() {
        out.error = error;
        return out;
    }
    out.data = data;
    out.scene = layout_chart(&out.spec, &out.data, options);
    out
}
