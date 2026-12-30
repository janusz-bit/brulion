//! Canvas 1.0, portal, interactive SVG drawing, and Bases RPC payloads.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum CanvasPortalStatus {
    Ok,
    Missing,
    Cycle,
    InvalidPath,
    InvalidCanvas,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CanvasPortalPreviewNode {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    pub is_portal: bool,
    pub portal_cycle: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CanvasPortalPreviewEdge {
    pub id: String,
    pub from_node: String,
    pub to_node: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CanvasPortalPreview {
    pub path: String,
    pub title: String,
    pub node_count: usize,
    pub edge_count: usize,
    pub truncated: bool,
    pub cycle_detected: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nodes: Vec<CanvasPortalPreviewNode>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edges: Vec<CanvasPortalPreviewEdge>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CanvasPortalInfo {
    pub target_path: String,
    pub portal_id: String,
    pub status: CanvasPortalStatus,
    pub closed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<CanvasPortalPreview>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CanvasInterdimensionalEdge {
    pub id: String,
    pub from_node: String,
    pub to_node: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_portal_node_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_inner_node_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_portal_node_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_inner_node_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_side: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_side: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_end: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_end: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CanvasNode {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subpath: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub portal: Option<CanvasPortalInfo>,
    /// The node as the file has it, when that says more than the other fields (another program's
    /// keys, a kind of its own). It goes with the node, so that one put back after a save has all of it again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CanvasEdge {
    pub id: String,
    pub from_node: String,
    pub to_node: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_side: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_side: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_end: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_end: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// As [`CanvasNode::source`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CanvasDocument {
    pub id: String,
    pub title: String,
    pub nodes: Vec<CanvasNode>,
    pub edges: Vec<CanvasEdge>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interdimensional_edges: Vec<CanvasInterdimensionalEdge>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CanvasReadParams {
    pub canvas_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CanvasSaveParams {
    pub canvas: CanvasDocument,
    /// The board `canvas` was made from, as `canvas.read` or an earlier `canvas.save` gave it, or as
    /// it was last sent. What differs between the two goes into the file, and what the file has got
    /// meanwhile from elsewhere stays: the answer is both, merged card by card. Left out, the board
    /// there is replaced whole. The order of the cards is `canvas`'s, or the file's when that changed
    /// since `base`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<CanvasDocument>,
    /// Sent by the view that has this board on the screen and shows the answer: the `vault.changed` of
    /// a board that had a file already has the reason `canvas`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_view: bool,
    /// The notebook the board is of. When another one is open, nothing is written and the call fails
    /// with code `other_vault`, as `page.write` does: a window may still hold a board of the notebook
    /// that was open before, and saves it by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault_path: Option<String>,
}

/// What a `canvas.save` did to the board's file. Anything but `none` is told by one `vault.changed`
/// with the reason `pages`, or `canvas` ([`CanvasSaveParams::from_view`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum CanvasFileChange {
    /// It said all of it already.
    None,
    Changed,
    /// There was none.
    Created,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CanvasSaveResult {
    /// The board as its file has it now.
    pub canvas: CanvasDocument,
    pub change: CanvasFileChange,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DrawingSummaryDto {
    pub path: String,
    pub name: String,
    pub is_excalidraw: bool,
    pub element_count: usize,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DrawingListResult {
    pub drawings: Vec<DrawingSummaryDto>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DrawingPointDto {
    pub x: f64,
    pub y: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pressure: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum DrawingElementKind {
    Freedraw,
    Rect,
    Diamond,
    Ellipse,
    Line,
    Arrow,
    Text,
    Image,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DrawingElementDto {
    pub id: String,
    pub kind: DrawingElementKind,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    #[serde(default)]
    pub points: Vec<DrawingPointDto>,
    /// As the file has it, in the terms of a light sheet. On a dark one it is shown as Excalidraw's
    /// dark mode shows it (`brulion_drawing::palette::dark_color`), but for a highlighter's.
    pub stroke_color: String,
    /// In the terms of a light sheet, as `stroke_color`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill_color: Option<String>,
    /// As Excalidraw counts it: a `Freedraw` is drawn about six times as thick as this
    /// (`brulion_drawing::stroke::outline_options`), all else as thick.
    pub stroke_width: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub svg_path: Option<String>,
    /// Opacity in 0..=100 (optional, defaults to 100).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<i32>,
    /// Stroke dash style: `"solid"`, `"dashed"`, or `"dotted"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke_dash: Option<String>,
    /// Clockwise rotation in radians around the element's center.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation: Option<f64>,
    /// Optional group identifier shared by grouped elements.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_id: Option<String>,
    /// Full Excalidraw `groupIds` stack (innermost first) for lossless round-trip.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub group_ids: Vec<String>,
    /// True when this freedraw stroke was drawn with the translucent highlighter tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlighter: Option<bool>,
    /// Explicit font size in scene pixels for `Text` elements.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f64>,
    /// Optional start arrowhead style (`"arrow"`, `"triangle"`, `"bar"`, `"dot"`, etc.) for `Line`/`Arrow`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_arrowhead: Option<String>,
    /// Optional end arrowhead style (`"arrow"`, `"triangle"`, `"bar"`, `"dot"`, etc.) for `Line`/`Arrow`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_arrowhead: Option<String>,
    /// Embedded file identifier for `Image` elements.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_id: Option<String>,
    /// An `Image` mirrored left to right, and upside down. A save keeps what the file says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flip_x: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flip_y: Option<bool>,
    /// Locked in Excalidraw (the slide under a drawing): neither selected nor erased. A save keeps
    /// what the file says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locked: Option<bool>,
    /// Excalidraw corner/curve roundness type (`0` = sharp/linear, `1..=3` = rounded/curved).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roundness: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DrawingSceneDto {
    pub path: String,
    pub width: f64,
    pub height: f64,
    pub dark_backing: bool,
    pub elements: Vec<DrawingElementDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paper_pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paper_spacing: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backdrop_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backdrop_page: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backdrop_opacity: Option<f64>,
    /// The pictures of the `Image` elements by `file_id`, as data URLs: those in the file, and those
    /// an Excalidraw note links to in the notebook. One that cannot be shown is left out.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pictures: BTreeMap<String, String>,
    /// The drawing was made on a slide or a page, the locked picture at its bottom: that keeps its own
    /// colours, and so does the ink on it, also with `dark_backing`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on_slide: bool,
    /// The file as read, for [`DrawingSaveParams::expected_hash`].
    pub hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DrawingReadParams {
    pub path: String,
}

/// The whole scene: a paper or a backdrop left out is taken off the drawing. What a scene does not
/// carry (pictures, frames, bindings) stays as it is in the file the scene was made from; an
/// Excalidraw file saved as one keeps every byte that did not change, also around its scene.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DrawingSaveParams {
    /// The ending is the format: `.svg` (inside `assets/`), `.excalidraw`, or `.excalidraw.md`, a
    /// note of the Obsidian Excalidraw plugin (both in any folder that is not hidden).
    #[serde(default)]
    pub path: Option<String>,
    /// Without a `path`: the file's name in `assets/`; an `.svg` when it has none of these endings.
    #[serde(default)]
    pub name: Option<String>,
    pub width: f64,
    pub height: f64,
    #[serde(default)]
    pub dark_backing: bool,
    pub elements: Vec<DrawingElementDto>,
    #[serde(default)]
    pub insert_into_page_id: Option<String>,
    #[serde(default)]
    pub paper_pattern: Option<String>,
    #[serde(default)]
    pub paper_spacing: Option<f64>,
    #[serde(default)]
    pub backdrop_path: Option<String>,
    #[serde(default)]
    pub backdrop_page: Option<u32>,
    #[serde(default)]
    pub backdrop_opacity: Option<f64>,
    /// `hash` of the `drawing.read` or `drawing.save` the scene was made from. When the file holds
    /// something else by now, nothing is written and the call fails with code `conflict`. With
    /// `only_new`, and for a file deleted since, it says what the new file takes over from (code
    /// `drawing_base_unknown` when the app no longer has that version). Left out, a drawing of this
    /// name is replaced whatever it holds, and a new one has only what the scene says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_hash: Option<String>,
    /// Makes a drawing and never replaces one: when the name is taken, nothing is written and the
    /// call fails with code `exists`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub only_new: bool,
    /// The notebook the drawing was begun in. When another one is open, nothing is written and the
    /// call fails with code `other_vault`, as `page.write` and `canvas.save` do: a board may still
    /// save a drawing of the notebook that was open before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DrawingSaveResult {
    /// Where the drawing is. A folder that is there in other letter case than asked for is taken
    /// as it is spelled.
    pub path: String,
    pub size_bytes: u64,
    pub element_count: usize,
    /// The file as written, for the next [`DrawingSaveParams::expected_hash`].
    pub hash: String,
    /// The drawing is saved, but could not be put into `insert_into_page_id`: why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insert_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DrawingImportExcalidrawParams {
    pub source_path: String,
    #[serde(default)]
    pub target_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DrawingImportExcalidrawResult {
    pub path: String,
    pub element_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CanvasSummaryDto {
    pub id: String,
    pub path: String,
    pub title: String,
    pub node_count: usize,
    pub edge_count: usize,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CanvasListResult {
    pub canvases: Vec<CanvasSummaryDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BaseColumnDto {
    pub id: String,
    pub label: String,
    pub property: String,
    pub type_name: String,
    pub editable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort_key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BaseCellDto {
    pub text: String,
    pub markdown: String,
    pub empty: bool,
    pub error: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BaseMapCoordinatesDto {
    pub lat: f64,
    pub lon: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BaseMapConfigDto {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_zoom: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_center: Option<BaseMapCoordinatesDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BaseRowDto {
    pub path: String,
    pub title: String,
    pub cells: Vec<BaseCellDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coordinates: Option<BaseMapCoordinatesDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marker_icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marker_color: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BaseGroupDto {
    pub key: String,
    pub label: String,
    pub value: String,
    pub rows: Vec<usize>,
    pub droppable: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub summary_texts: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BaseViewTabDto {
    pub index: usize,
    pub name: String,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RichBaseBlock {
    pub index: usize,
    pub start_line: usize,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub active_view: usize,
    pub views: Vec<BaseViewTabDto>,
    pub kind: String,
    pub columns: Vec<BaseColumnDto>,
    pub rows: Vec<BaseRowDto>,
    pub groups: Vec<BaseGroupDto>,
    pub total: usize,
    pub limited: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_property: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub map_config: Option<BaseMapConfigDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BaseFileSummaryDto {
    pub path: String,
    pub name: String,
    pub view_count: usize,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BasesListResult {
    pub bases: Vec<BaseFileSummaryDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BasesEvaluateParams {
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub yaml: Option<String>,
    #[serde(default)]
    pub view_name: Option<String>,
    #[serde(default)]
    pub view_index: Option<usize>,
    #[serde(default)]
    pub current_page_id: Option<String>,
    #[serde(default)]
    pub month: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BasesEvaluateResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub yaml: String,
    /// Content hash of the `.base` file as read from disk, for
    /// [`BasesSaveParams::expected_hash`]. Absent when evaluating unsaved YAML or the default view.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    pub result: RichBaseBlock,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BasesSaveParams {
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub yaml: Option<String>,
    #[serde(default)]
    pub row_page_id: Option<String>,
    #[serde(default)]
    pub property: Option<String>,
    #[serde(default)]
    pub value: Option<String>,
    #[serde(default)]
    pub value_type: Option<String>,
    /// For saving a `.base` file: content hash of the file as it was opened or last saved. When
    /// the file changed externally meanwhile, nothing is written and the call fails with code
    /// `conflict`; when it was deleted meanwhile, nothing is written and the call fails with code
    /// `not_found`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_hash: Option<String>,
    /// For creating a new `.base` file: never replace an existing base (including letter case or
    /// NFC/NFD diacritic variants). Fails with code `exists`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub only_new: bool,
    /// For editing a single row property (`row_page_id` + `property`): the cell's text when
    /// editing began. When the note holds another value now (not `expected_value` and not
    /// `value`), nothing is written and the call fails with code `conflict`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_value: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BasesSaveResult {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Content hash of the saved `.base` file, for the next [`BasesSaveParams::expected_hash`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BaseCellEditDto {
    pub row_page_id: String,
    pub property: String,
    #[serde(default)]
    pub value: Option<String>,
    #[serde(default)]
    pub value_type: Option<String>,
    /// The cell's text when editing began (or prior value for undo/redo). When the note holds
    /// another value now (not `expected_value` and not `value`), the cell is refused with code
    /// `conflict` and nothing is written for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_value: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BasesSaveCellsParams {
    pub cells: Vec<BaseCellEditDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BaseCellSaveOutcomeDto {
    pub index: usize,
    pub row_page_id: String,
    pub property: String,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BasesSaveCellsResult {
    pub ok: bool,
    pub results: Vec<BaseCellSaveOutcomeDto>,
    pub saved_count: usize,
    pub refused_count: usize,
    pub modified_pages: usize,
}
