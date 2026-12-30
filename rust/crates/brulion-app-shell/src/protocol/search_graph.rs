//! Full-text search, saved searches, tags, graph view/config, and vault-wide replace payloads.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

// ---- Search, Tags & Graph -----------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum SearchResultKind {
    Page,
    Block,
    Task,
    Journal,
    /// A file of the notebook that is no note — a PDF, a document, a picture — found by its
    /// text or its name ([`SearchResult::attachment`] says where).
    Attachment,
}

/// What kind of file an attachment found by the search is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum SearchAttachmentFormat {
    Pdf,
    Picture,
    Docx,
    Pptx,
    Odt,
    Epub,
    Xlsx,
    Ods,
    Odp,
    Rtf,
    Doc,
    Ppt,
}

/// Where in an attachment the search found its text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SearchAttachment {
    /// The file's path in the notebook.
    pub path: String,
    pub format: SearchAttachmentFormat,
    /// The best matching page of a PDF, slide of a presentation, sheet of a spreadsheet or part
    /// of a document (1-based); absent when only the file's name matched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<usize>,
    /// How many pages (slides, sheets, parts) the file has, when it could be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_count: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub id: String,
    pub page_id: String,
    pub page_title: String,
    pub folder_name: String,
    pub kind: SearchResultKind,
    pub snippet: String,
    pub matched_terms: Vec<String>,
    pub tags: Vec<String>,
    pub extra_matches: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    /// Set for `kind: "attachment"`: the file and the page the text was found on. `pageId` is
    /// then the file's path, `pageTitle` its name, `extraMatches` its other pages that match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment: Option<SearchAttachment>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SearchQueryParams {
    pub query: String,
    #[serde(default)]
    pub semantic: Option<bool>,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub case_sensitive: Option<bool>,
    #[serde(default)]
    pub regex: Option<bool>,
    #[serde(default)]
    pub sort: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SearchQueryResult {
    pub query: String,
    pub total: usize,
    pub results: Vec<SearchResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explain: Option<String>,
    /// Attachments whose text is not read yet (the reading goes on with every query): absent
    /// when none is left, so the same query asked again gives no more files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments_pending: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TagEntry {
    pub name: String,
    pub count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    pub page_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TagsListResult {
    pub tags: Vec<TagEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GraphNode {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_today: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_journal: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mtime: Option<i64>,
    pub connections: usize,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GraphEdge {
    pub source: String,
    pub target: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GraphDataParams {
    #[serde(default)]
    pub center_page_id: Option<String>,
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub depth: Option<usize>,
    #[serde(default)]
    pub include_tags: Option<bool>,
    #[serde(default)]
    pub include_missing: Option<bool>,
    #[serde(default)]
    pub include_attachments: Option<bool>,
    #[serde(default)]
    pub include_orphans: Option<bool>,
    #[serde(default)]
    pub incoming: Option<bool>,
    #[serde(default)]
    pub outgoing: Option<bool>,
    #[serde(default)]
    pub neighbor_links: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GraphDataResult {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub color_groups: Vec<GraphColorGroupDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config: Option<GraphConfigDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ReplaceSample {
    pub line: usize,
    pub before: String,
    pub after: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ReplaceFileMatch {
    pub page_id: String,
    pub page_title: String,
    pub count: usize,
    /// The file as previewed, for [`ReplaceApplyParams::expected_hashes`].
    pub hash: String,
    pub samples: Vec<ReplaceSample>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ReplacePreviewParams {
    pub find: String,
    pub replace: String,
    #[serde(default)]
    pub case_sensitive: Option<bool>,
    #[serde(default)]
    pub regex: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ReplacePreviewResult {
    pub total_matches: usize,
    pub files: Vec<ReplaceFileMatch>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ReplaceApplyParams {
    pub find: String,
    pub replace: String,
    #[serde(default)]
    pub case_sensitive: Option<bool>,
    #[serde(default)]
    pub regex: Option<bool>,
    #[serde(default)]
    pub page_ids: Option<Vec<String>>,
    /// `hash` of `replace.preview` by page: a page whose file holds something else by now is left
    /// alone and named in [`ReplaceApplyResult::changed`].
    #[serde(default)]
    pub expected_hashes: Option<BTreeMap<String, String>>,
}

/// A page a replace, or its undo, left as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ReplacePageRef {
    pub page_id: String,
    pub page_title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ReplaceApplyResult {
    pub replaced_count: usize,
    pub modified_pages: usize,
    /// Left alone: changed or gone since the preview.
    pub changed: Vec<ReplacePageRef>,
    /// Left alone: could not be read as UTF-8 text or written.
    pub failed: Vec<ReplacePageRef>,
    /// What `replace.undo` takes. `None` when nothing was written, and when `modified_pages` are
    /// more text than the app keeps in memory for an undo: their old versions are in the History.
    #[serde(default)]
    pub undo_token: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ReplaceUndoParams {
    /// [`ReplaceApplyResult::undo_token`] of the last replace.
    pub token: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ReplaceUndoResult {
    pub restored_pages: usize,
    /// Left alone: they no longer hold what the replace wrote.
    pub changed: Vec<ReplacePageRef>,
    /// Could not be written; the same token tries these again.
    pub failed: Vec<ReplacePageRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GraphColorGroupDto {
    pub query: String,
    pub color: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GraphConfigDto {
    #[serde(default)]
    pub color_groups: Vec<GraphColorGroupDto>,
    #[serde(default)]
    pub show_tags: bool,
    #[serde(default)]
    pub show_attachments: bool,
    #[serde(default)]
    pub show_orphans: bool,
    #[serde(default)]
    pub show_arrows: bool,
    #[serde(default)]
    pub center_strength: f64,
    #[serde(default)]
    pub repel_strength: f64,
    #[serde(default)]
    pub link_strength: f64,
    #[serde(default)]
    pub link_distance: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GraphSaveConfigParams {
    pub config: GraphConfigDto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TagsRenameParams {
    pub old_tag: String,
    pub new_tag: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TagsRenameResult {
    pub updated_pages: usize,
    pub replacements: usize,
    pub tags: Vec<TagEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TagsBlocksParams {
    pub tag: String,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub offset: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TagBlockPreviewDto {
    pub page_id: String,
    pub page_title: String,
    pub block_id: String,
    pub line: usize,
    pub text: String,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TagsBlocksResult {
    pub items: Vec<TagBlockPreviewDto>,
    #[serde(default)]
    pub total: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SavedSearchDto {
    pub id: String,
    pub name: String,
    pub query: String,
    #[serde(default)]
    pub semantic: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SearchSavedListResult {
    pub items: Vec<SavedSearchDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SearchSaveParams {
    pub name: String,
    pub query: String,
    #[serde(default)]
    pub semantic: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SearchDeleteParams {
    pub id: String,
}
