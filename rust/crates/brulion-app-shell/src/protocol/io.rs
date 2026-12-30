//! Import/export formats, format conversion, QR codes, CSV analysis, WASM import, and single-page export payloads.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct IoFormatEntry {
    pub id: String,
    pub name: String,
    pub extensions: Vec<String>,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct IoFormatsResult {
    pub import_formats: Vec<IoFormatEntry>,
    pub export_formats: Vec<IoFormatEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct IoExportPlanParams {
    pub format: String,
    #[serde(default)]
    pub scope: Option<String>,
    #[serde(default)]
    pub page_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct IoExportPlanResult {
    pub file_count: usize,
    pub preview_path: String,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct QrPartDto {
    pub index: usize,
    pub total: usize,
    pub size: usize,
    pub rows: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageQrResult {
    pub page_id: String,
    pub title: String,
    pub truncated: bool,
    pub parts: Vec<QrPartDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FormatConvertParams {
    #[serde(default)]
    pub normalize_yaml_properties: bool,
    #[serde(default)]
    pub links_to_wikilinks: bool,
    #[serde(default)]
    pub wikilinks_to_markdown: bool,
    #[serde(default)]
    pub dry_run: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FormatConvertResult {
    pub modified_pages: usize,
    pub changes: usize,
    pub dry_run: bool,
    pub sample_paths: Vec<String>,
}

// ---- Milestone 4B: QR Codes (Block/Pairing/Receive), CSV Analysis, WASM Import & Single-Page Export ----

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageQrParams {
    pub page_id: String,
    #[serde(default)]
    pub block_index: Option<usize>,
    #[serde(default)]
    pub format: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct QrEncodeParams {
    #[serde(default)]
    pub title: String,
    pub text: String,
    #[serde(default)]
    pub max_part_bytes: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct QrReceiveParams {
    #[serde(default)]
    pub title: Option<String>,
    pub text: String,
    /// `"page"` (create a new note) or `"journal"` (append to today's journal).
    #[serde(default)]
    pub target: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct QrReceiveResult {
    pub ok: bool,
    pub page_id: String,
    pub path: String,
    pub title: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CsvColumnMappingDto {
    #[serde(default)]
    pub property: String,
    #[serde(default)]
    pub kind: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CsvImportOptionsDto {
    /// `"pages"` | `"table"`
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub encoding: Option<String>,
    #[serde(default)]
    pub separator: Option<String>,
    #[serde(default)]
    pub header: Option<bool>,
    #[serde(default)]
    pub title_column: Option<String>,
    #[serde(default)]
    pub title_template: Option<String>,
    #[serde(default)]
    pub folder_template: Option<String>,
    #[serde(default)]
    pub body_column: Option<String>,
    #[serde(default)]
    pub list_separator: Option<String>,
    #[serde(default)]
    pub columns: BTreeMap<String, CsvColumnMappingDto>,
    #[serde(default)]
    pub base: Option<bool>,
    #[serde(default)]
    pub attachments: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CsvColumnInfoDto {
    pub name: String,
    pub property: String,
    pub inferred: String,
    pub kind: String,
    pub list_separator: String,
    pub attachments: bool,
    pub filled: i32,
    pub sample: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CsvFileAnalysisDto {
    pub path: String,
    pub name: String,
    pub encoding: String,
    pub encoding_detected: bool,
    pub separator: String,
    pub header: bool,
    pub columns: Vec<CsvColumnInfoDto>,
    pub rows: Vec<Vec<String>>,
    pub row_count: i32,
    pub title_column: String,
    pub body_column: String,
    pub titles: Vec<String>,
    pub sample_page: String,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct IoCsvAnalysisResult {
    pub files: Vec<CsvFileAnalysisDto>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct IoMemoryFileDto {
    pub path: String,
    pub content_base64: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct IoAnalyzeCsvParams {
    pub files: Vec<IoMemoryFileDto>,
    #[serde(default)]
    pub flavor: Option<String>,
    #[serde(default)]
    pub options: Option<CsvImportOptionsDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct IoImportFilesParams {
    pub importer_id: String,
    pub files: Vec<IoMemoryFileDto>,
    #[serde(default)]
    pub target_folder: Option<String>,
    #[serde(default)]
    pub dry_run: Option<bool>,
    #[serde(default)]
    pub csv_options: Option<CsvImportOptionsDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct IoImportFilesResult {
    pub importer_id: String,
    pub dry_run: bool,
    pub imported_pages: usize,
    pub imported_assets: usize,
    pub skipped: usize,
    pub sample_paths: Vec<String>,
    pub warnings: Vec<String>,
    pub target_folder: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct IoExportPageParams {
    pub page_id: String,
    /// `"pdf"` | `"html-single"` | `"markdown"` | `"docx"` | `"pandoc"` | `"json"`
    pub format: String,
    #[serde(default)]
    pub paper_size: Option<String>,
    #[serde(default)]
    pub margin_mm: Option<f64>,
    #[serde(default)]
    pub include_toc: Option<bool>,
    #[serde(default)]
    pub page_numbers: Option<bool>,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub password_hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct IoExportPageResult {
    pub format: String,
    pub file_name: String,
    pub mime_type: String,
    pub content_base64: String,
    pub size_bytes: usize,
    pub protected: bool,
    pub warnings: Vec<String>,
}
