//! Rich note block payloads (calc, formula tables, dataview, diagrams, charts, transclusions, embeds) and interactive table ops.

use serde::{Deserialize, Serialize};

use super::{PageDetail, PageFootnoteDto, RichBaseBlock};

// ---- Rich Note Blocks (Calc, Formula Tables, Dataview, Diagrams, Charts, Transclusions) ---------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RichCalcLine {
    pub line: usize,
    pub expression: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RichCalcBlock {
    pub index: usize,
    pub start_line: usize,
    pub source: String,
    pub lines: Vec<RichCalcLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RichInlineCalc {
    pub line: usize,
    pub token: String,
    pub expression: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RichTableCell {
    pub value: String,
    pub is_formula: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RichTableBlock {
    pub index: usize,
    pub start_line: usize,
    pub headers: Vec<String>,
    #[serde(default)]
    pub alignments: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub evaluated_cells: Vec<Vec<RichTableCell>>,
    pub has_formulas: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum RichDataviewKind {
    Table,
    List,
    Task,
    Calendar,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RichCellValue {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RichDataviewItem {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RichDataviewBlock {
    pub index: usize,
    pub start_line: usize,
    pub source: String,
    pub kind: RichDataviewKind,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<RichCellValue>>,
    pub items: Vec<RichDataviewItem>,
    pub total: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RichDiagramBlock {
    pub index: usize,
    pub start_line: usize,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub svg: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RichChartBlock {
    pub index: usize,
    pub start_line: usize,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub svg: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum RichTransclusionKind {
    Block,
    Page,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RichTransclusion {
    pub kind: RichTransclusionKind,
    pub token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_page_id: Option<String>,
    pub target_title: String,
    pub snippet: String,
    pub found: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum RichXEmbedSourceKind {
    /// Official `<blockquote class="twitter-tweet">` HTML embed (with optional widgets.js script).
    Html,
    /// Obsidian-style `![](https://x.com/.../status/...)` or `![[https://x.com/.../status/...]]`.
    MarkdownImage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RichXEmbedRun {
    Text { text: String },
    Link { label: String, href: String },
    Break,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RichXEmbedBlock {
    pub index: usize,
    pub start_line: usize,
    pub source: String,
    pub source_kind: RichXEmbedSourceKind,
    pub status_id: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme_hint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hide_thread: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hide_cards: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paragraphs: Vec<Vec<RichXEmbedRun>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum RichYouTubeEmbedSourceKind {
    Html,
    MarkdownImage,
    Macro,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RichYouTubeEmbedBlock {
    pub index: usize,
    pub start_line: usize,
    pub source: String,
    pub source_kind: RichYouTubeEmbedSourceKind,
    pub video_id: String,
    pub url: String,
    pub embed_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_seconds: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playlist_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_shorts: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum RichMediaEmbedProvider {
    Vimeo,
    Spotify,
    SoundCloud,
    Loom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum RichMediaEmbedSourceKind {
    Html,
    MarkdownImage,
    Macro,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RichMediaEmbedBlock {
    pub index: usize,
    pub start_line: usize,
    pub source: String,
    pub source_kind: RichMediaEmbedSourceKind,
    pub provider: RichMediaEmbedProvider,
    pub item_id: String,
    pub resource_kind: String,
    pub url: String,
    pub embed_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_seconds: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum RichSocialEmbedProvider {
    Bluesky,
    Reddit,
    CodePen,
    Figma,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum RichSocialEmbedSourceKind {
    Html,
    MarkdownImage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RichSocialEmbedRun {
    Text { text: String },
    Link { label: String, href: String },
    Break,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RichSocialEmbedBlock {
    pub index: usize,
    pub start_line: usize,
    pub source: String,
    pub source_kind: RichSocialEmbedSourceKind,
    pub provider: RichSocialEmbedProvider,
    pub item_id: String,
    pub resource_kind: String,
    pub url: String,
    pub embed_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub community: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paragraphs: Vec<Vec<RichSocialEmbedRun>>,
}

/// Parsed ```` ```view ```` fenced block referencing an extension view (`<extension>/<view>`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RichExtensionViewBlock {
    pub index: usize,
    pub start_line: usize,
    pub source: String,
    pub extension_id: String,
    pub view_id: String,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub params: std::collections::BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageRichBlocksResult {
    pub page_id: String,
    pub calc_blocks: Vec<RichCalcBlock>,
    pub inline_calcs: Vec<RichInlineCalc>,
    pub tables: Vec<RichTableBlock>,
    pub dataviews: Vec<RichDataviewBlock>,
    pub diagrams: Vec<RichDiagramBlock>,
    pub charts: Vec<RichChartBlock>,
    pub transclusions: Vec<RichTransclusion>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bases: Vec<RichBaseBlock>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extension_views: Vec<RichExtensionViewBlock>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub footnotes: Vec<PageFootnoteDto>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub x_embeds: Vec<RichXEmbedBlock>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub youtube_embeds: Vec<RichYouTubeEmbedBlock>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media_embeds: Vec<RichMediaEmbedBlock>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub social_embeds: Vec<RichSocialEmbedBlock>,
}

// ---------------------------------------------------------------------------
// Milestone 6B: Interactive Tables, Journal Context, AllPages Meta, Tags & Saved Searches
// ---------------------------------------------------------------------------

/// A table's cells as written in the note, as [`RichTableBlock`] gave them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TableCells {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum TableOp {
    #[serde(rename_all = "camelCase")]
    SetCell {
        /// `-1` edits a header cell; `0..` edits a body row cell.
        row: i32,
        col: usize,
        value: String,
        /// The table as it was shown when the typing began; `row` and `col` are places in it.
        /// The value goes to that very row, wherever it is by now. A cell that reads otherwise
        /// is not written over, and a row that is gone is not guessed: what was typed goes into
        /// a row of its own (`TableMutateResult::draft_kept_beside`), or, when the table itself
        /// is no longer there (no row is as it was) or the column has another heading, the call
        /// fails with code `conflict`. Without it the value is written at `row` and `col` as
        /// they are.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base: Option<TableCells>,
    },
    #[serde(rename_all = "camelCase")]
    AddRow {
        #[serde(default)]
        at: Option<usize>,
    },
    #[serde(rename_all = "camelCase")]
    DeleteRow { row: usize },
    #[serde(rename_all = "camelCase")]
    MoveRow { from: usize, to: usize },
    #[serde(rename_all = "camelCase")]
    AddColumn {
        #[serde(default)]
        at: Option<usize>,
        #[serde(default)]
        header: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    DeleteColumn { col: usize },
    #[serde(rename_all = "camelCase")]
    MoveColumn { from: usize, to: usize },
    #[serde(rename_all = "camelCase")]
    SetAlignment {
        col: usize,
        /// `"left"` | `"center"` | `"right"`
        align: String,
    },
    #[serde(rename_all = "camelCase")]
    SortByColumn { col: usize, ascending: bool },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TableMutateParams {
    pub page_id: String,
    pub table_index: usize,
    pub op: TableOp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TableMutateResult {
    pub page: PageDetail,
    pub rich_blocks: PageRichBlocksResult,
    /// After a `setCell` with a `base`: the cell had changed under the typing (or its row was
    /// gone), so what was typed is in a new row of its own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub draft_kept_beside: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TableExportCsvParams {
    pub page_id: String,
    pub table_index: usize,
    #[serde(default)]
    pub separator: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TableExportCsvResult {
    pub csv: String,
    pub rows: usize,
    pub cols: usize,
}

// `journal.capture`: the line quick capture takes down into today's journal.
