//! Extensions, host overlay, user macros, approvals, settings, contributions, questions, and sandbox payloads.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

// ---- Phase 9 M2 Extensions: Extensions, Backups, IO & Projects ----------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionCommandRef {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The keyboard shortcut the command suggests (`key` of `brulion.command`'s table or of a
    /// plugin's manifest), as the extension wrote it. None: it suggests none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionViewRef {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// `meta.panel`: `"page"`, `"journal"`, `"all"`, or `"sidebar"`. None when not a panel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionSummary {
    pub id: String,
    pub name: String,
    pub description: String,
    pub enabled: bool,
    pub built_in: bool,
    pub trusted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub customized: Option<bool>,
    /// The commands lists offer of a built-in or a WASM plugin that may run. Of a Luau page or
    /// file only the app's VM knows them: `ExtensionAppOverlayDto::commands`.
    pub commands: Vec<ExtensionCommandRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub views: Option<Vec<ExtensionViewRef>>,
    /// The events a WASM plugin that may run reacts to (`hooks` of its manifest): the desktop and
    /// Android app starts its VM for them. Of a Luau page or file only that VM knows them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reactions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionInputRuleDto {
    pub extension: String,
    pub r#match: String,
    pub replace: String,
    #[serde(default)]
    pub word: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionTagStyleDto {
    pub extension: String,
    pub tag: String,
    pub tint: String,
    #[serde(default)]
    pub fill: bool,
    #[serde(default)]
    pub bar: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionViewReplacementDto {
    pub extension: String,
    pub extension_title: String,
    pub builtin: String,
    pub view: String,
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub params: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionDestinationDto {
    pub extension: String,
    pub extension_title: String,
    pub view_id: String,
    pub label: String,
    #[serde(default)]
    pub icon: String,
}

/// A command of a notebook extension as the command palette offers it. The two texts are the
/// extension's own and untrusted: one line, no control characters, cut to length
/// (`ext_overlay::one_line_label`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionPaletteCommandDto {
    pub extension: String,
    pub extension_title: String,
    pub command_id: String,
    pub label: String,
    /// The keyboard shortcut the command suggests (`brulion.command(…, { key = "Ctrl+Alt+W" })`),
    /// as the extension wrote it: the window takes it only while nothing else has it
    /// (docs/EXTENSIONS.md "Commands"). None: it suggests none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

fn is_zero_u64(v: &u64) -> bool {
    *v == 0
}

/// Cardinality governing how multiple plugin registrations for the same UI slot resolve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum SlotCardinality {
    Single,
    List,
    Keyed,
    Chain,
    #[default]
    Wrap,
}

/// Declarative UI slot decorator registered by a plugin (`brulion.app.decorate` or ABI v2 manifest).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionDecoratorDto {
    pub extension: String,
    pub extension_title: String,
    #[serde(default)]
    pub generation: u64,
    pub id: String,
    pub slot: String,
    #[serde(default)]
    pub cardinality: SlotCardinality,
    #[serde(default)]
    pub priority: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<i32>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub entry_key: String,
    pub view: String,
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub params: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionAppOverlayDto {
    pub revision: u64,
    #[serde(default)]
    pub contributions: Vec<ExtensionContributionDto>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub decorators: Vec<ExtensionDecoratorDto>,
    #[serde(default)]
    pub theme_vars: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub theme_var_owners: BTreeMap<String, String>,
    #[serde(default)]
    pub input_rules: Vec<ExtensionInputRuleDto>,
    #[serde(default)]
    pub tag_styles: Vec<ExtensionTagStyleDto>,
    #[serde(default)]
    pub view_replacements: Vec<ExtensionViewReplacementDto>,
    #[serde(default)]
    pub destinations: Vec<ExtensionDestinationDto>,
    /// The commands the palette offers of the notebook's extensions that may run: switched on
    /// and approved in the version on disk, or loaded for this run (`live`). The built-ins'
    /// are in `ExtensionSummary::commands`.
    #[serde(default)]
    pub commands: Vec<ExtensionPaletteCommandDto>,
    /// The extensions loaded for this run of the app over the remote control
    /// (`brulion-cli app load`), by id: they have no page to switch on or to approve.
    #[serde(default)]
    pub live: Vec<String>,
    /// The built-ins in whose place other code runs: a page's with `overrides:`, or one loaded for
    /// this run. Their commands are that code's, so Restricted mode offers none of them.
    #[serde(default)]
    pub replaced: Vec<String>,
    /// Told by the desktop and Android VM only: every extension it runs whose commands the shell
    /// cannot know (its Luau, and a WASM note in a built-in's place), by the id of
    /// `extensions.list`. Never sent to the window.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub running: Vec<String>,
    /// Live WASM Plugin Kernel inspection entries pushed by the desktop/Android host VM.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runtime_plugins: Vec<RuntimePluginInspectDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionsListResult {
    pub extensions: Vec<ExtensionSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overlay: Option<ExtensionAppOverlayDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionsToggleParams {
    pub id: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionsToggleResult {
    pub extension: ExtensionSummary,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionsRunCommandParams {
    pub extension_id: String,
    pub command_id: String,
    /// The name of the page on screen (`ctx.page`); none when the view on screen is no page.
    #[serde(default)]
    pub page: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionsRunCommandResult {
    pub ok: bool,
    pub message: String,
    /// The command asks something (`brulion.ask`, `choose`, `form`): `extensions.answerQuestion`
    /// with its `serial` goes on with it. Nothing is written before the command has ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<ExtensionQuestionDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionIdParams {
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionSaveSourceParams {
    pub id: String,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionSourceResult {
    pub id: String,
    pub name: String,
    pub built_in: bool,
    pub customized: bool,
    pub source: String,
    pub default_source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
}

// ---- Milestone 9B: User Macros & Plugin/Extension UX (Desktop, Android & WASM) ------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct UserMacroEntry {
    pub id: String,
    pub name: String,
    pub trigger: String,
    pub body: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub built_in: bool,
    #[serde(default)]
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct MacrosListResult {
    pub macros: Vec<UserMacroEntry>,
    /// Why `.brulion/macros.json` could not be read, in the user's words; `macros` holds the
    /// built-in ones only then and every change is refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_problem: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct MacrosSaveParams {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub trigger: Option<String>,
    pub body: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct MacrosSaveResult {
    #[serde(rename = "macro")]
    pub entry: UserMacroEntry,
    pub macros: Vec<UserMacroEntry>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct MacrosDeleteParams {
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct MacrosDeleteResult {
    pub deleted: bool,
    pub id: String,
    pub macros: Vec<UserMacroEntry>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct MacrosExpandParams {
    pub source: String,
    #[serde(default)]
    pub page_path: Option<String>,
    #[serde(default)]
    pub page_title: Option<String>,
    #[serde(default)]
    pub selection: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct MacrosExpandResult {
    pub ok: bool,
    pub expanded: String,
    /// `"ok" | "approval" | "off" | "error" | "unknown"`
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extension_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extension_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extension_path: Option<String>,
    #[serde(default)]
    pub built_in: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionDiffLineDto {
    /// `"context" | "add" | "remove"`
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_line: Option<usize>,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionApprovalReviewParams {
    pub id: String,
    #[serde(default)]
    pub path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionApprovalReviewResult {
    pub id: String,
    pub path: String,
    pub title: String,
    pub hash: String,
    /// There is an earlier version to compare with: the approved one, or the built-in it replaces.
    pub before: bool,
    /// An earlier version was approved, but its code had no room in the store: `before` is false
    /// and all of the code is in `diff_lines`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub approved_code_gone: bool,
    pub builtin: String,
    pub added: usize,
    pub removed: usize,
    pub permissions: Vec<String>,
    pub new_permissions: Vec<String>,
    pub diff_lines: Vec<ExtensionDiffLineDto>,
    pub approved: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionApproveVersionParams {
    pub id: String,
    #[serde(default)]
    pub path: Option<String>,
    pub expected_hash: String,
    /// Also switch the extension on, when what is on disk is still the version of
    /// `expected_hash` (which must then be given).
    #[serde(default)]
    pub enable: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionApproveVersionResult {
    /// `"ok" | "changed" | "not_found" | "not_enabled"` (approved, but it could not be switched
    /// on: `message` says why)
    pub outcome: String,
    pub hash: String,
    /// `"approval"`: waits for approval; `"approved"`: approved, its switch as it was; `"on"`:
    /// approved and switched on; `"off"`: approved, but not switched on; `"unknown"`.
    pub state: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionSettingChoiceDto {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionSettingRowDto {
    pub key: String,
    /// `"heading" | "toggle" | "number" | "text" | "choice" | "button"`
    pub kind: String,
    pub label: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub placeholder: String,
    #[serde(default)]
    pub unit: String,
    #[serde(default)]
    pub value: serde_json::Value,
    #[serde(default)]
    pub default_value: serde_json::Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
    #[serde(default)]
    pub choices: Vec<ExtensionSettingChoiceDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionSettingsParams {
    pub extension_id: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionSetSettingParams {
    pub extension_id: String,
    pub key: String,
    pub value: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionSettingsResult {
    pub extension_id: String,
    pub title: String,
    pub rows: Vec<ExtensionSettingRowDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionContributionDto {
    pub extension: String,
    pub extension_title: String,
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub generation: u64,
    pub id: String,
    /// Documented slots from `docs/EXTENSIONS.md`: `"sidebar" | "toolbar" | "statusbar" | "pageMenu" | "blockMenu" | "slash" | "tabMenu" | "folderMenu" | "bottomNav" | "keyboardToolbar" | "share" | "page.header" | "page.footer" | "agents.composer.controls" | "agents.composer.below"` (plus legacy `"mobileBar"` alias).
    pub slot: String,
    pub label: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub title: String,
    /// What it does: `"command"` runs the extension's command `target`, `"view"` opens its view,
    /// `"page"` a page, `"run"` a command of the palette, `"insert"` writes Markdown; `"app"` is
    /// asked and written by the shell itself (`extensions.activateContribution`), on every
    /// platform. None: it only shows its label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<i32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionContributionsParams {
    #[serde(default)]
    pub slot: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionContributionsResult {
    pub revision: u64,
    pub items: Vec<ExtensionContributionDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionQuestionFieldDto {
    pub key: String,
    /// `"text" | "number"`
    pub kind: String,
    pub label: String,
    #[serde(default)]
    pub placeholder: String,
    #[serde(default)]
    pub unit: String,
    #[serde(default)]
    pub text_value: String,
    #[serde(default)]
    pub number_value: f64,
    #[serde(default)]
    pub step: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionQuestionDto {
    pub serial: u64,
    pub extension_id: String,
    pub extension_title: String,
    /// `"ask" | "choose" | "form"`
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub details: String,
    #[serde(default)]
    pub placeholder: String,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub fields: Vec<ExtensionQuestionFieldDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionActivateContributionParams {
    pub extension: String,
    pub id: String,
    pub slot: String,
    /// The page the item was used on: the page of a page's or a tab's menu, the page of the block
    /// (`blockMenu`, `slash`, `keyboardToolbar`), the page shared from Brulion (`share`). A
    /// command gets its name as `ctx.page`.
    #[serde(default)]
    pub page_path: Option<String>,
    /// The 0-based line of the block in `page_path` (`blockMenu`, `slash`, `keyboardToolbar`):
    /// a command gets that block as `ctx.block`.
    #[serde(default)]
    pub line: Option<i32>,
    /// What is selected in the editor on screen (`ctx.selection`); the shell keeps at most
    /// 200 000 characters of it.
    #[serde(default)]
    pub selection: Option<String>,
    /// `folderMenu`: the tree row's path from the notebook's root (`ctx.path`), "" for its root.
    #[serde(default)]
    pub path: Option<String>,
    /// `folderMenu`: the row is a folder (`ctx.folder`); else a page or an attachment.
    #[serde(default)]
    pub folder: bool,
    /// `share`: what is shared (`ctx.shared`).
    #[serde(default)]
    pub shared: Option<ExtensionSharedDto>,
}

/// What a share action of an extension is given (`ctx.shared`, docs/EXTENSIONS.md "Items of the
/// UI").
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionSharedDto {
    /// Shared into Brulion: the text as edited in the dialog; a page shared from Brulion: its
    /// Markdown as stored.
    #[serde(default)]
    pub text: String,
    /// The share's title (a web page's, the first file's name) or the shared page's name.
    #[serde(default)]
    pub title: String,
    /// `true`: another app shared it into Brulion; `false`: a page is shared from Brulion.
    #[serde(default)]
    pub incoming: bool,
    /// The readable text files shared into Brulion.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<ExtensionSharedFileDto>,
}

/// One readable `.md` / `.txt` file of a share (`ctx.shared.files`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionSharedFileDto {
    pub name: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionActivateContributionResult {
    pub ok: bool,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_destination: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_page_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub insert_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub question: Option<ExtensionQuestionDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionAnswerQuestionParams {
    pub serial: u64,
    #[serde(default)]
    pub cancelled: bool,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub choice: Option<String>,
    #[serde(default)]
    pub form_values: Option<serde_json::Map<String, serde_json::Value>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionAnswerQuestionResult {
    pub ok: bool,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_question: Option<ExtensionQuestionDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionSandboxRenderViewParams {
    pub extension_id: String,
    #[serde(default)]
    pub view_id: Option<String>,
    #[serde(default)]
    pub action: Option<String>,
    #[serde(default)]
    pub payload: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionSandboxRenderViewResult {
    pub ok: bool,
    pub extension_id: String,
    pub view_id: String,
    pub title: String,
    pub runtime: String,
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub generation: u64,
    pub root: serde_json::Value,
    pub logs: Vec<String>,
    pub duration_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub question: Option<ExtensionQuestionDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionSandboxEvalConsoleParams {
    pub code: String,
    #[serde(default)]
    pub extension_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionSandboxEvalConsoleResult {
    pub ok: bool,
    pub output: String,
    pub logs: Vec<String>,
    pub duration_ms: u64,
    pub mutated_paths: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

// ---- Plugin Kernel Stage 1: runtime.inspect & plugin.docs.* ------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PluginEffectDto {
    pub plugin_id: String,
    pub generation: u64,
    pub kind: String,
    pub key: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PluginManifestToolDto {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub input_schema: serde_json::Value,
    #[serde(default)]
    pub mutates: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PluginManifestToolsetDto {
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub default_enabled: bool,
    #[serde(default)]
    pub tools: Vec<PluginManifestToolDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PluginManifestSeamDto {
    pub seam: String,
    pub key: String,
    #[serde(default)]
    pub label: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RuntimePluginInspectDto {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
    pub generation: u64,
    pub abi_version: i32,
    #[serde(default)]
    pub ephemeral: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source_lang: String,
    #[serde(default)]
    pub declared_caps: Vec<String>,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(default)]
    pub missing_requires: Vec<String>,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default)]
    pub effects: Vec<PluginEffectDto>,
    #[serde(default)]
    pub docs_topics: Vec<String>,
    #[serde(default)]
    pub toolset_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub toolsets: Vec<PluginManifestToolsetDto>,
    #[serde(default)]
    pub seam_keys: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seams: Vec<PluginManifestSeamDto>,
    #[serde(default)]
    pub middleware: Vec<String>,
    #[serde(default, skip_serializing_if = "is_zero_i32")]
    pub middleware_priority: i32,
}

fn is_zero_i32(v: &i32) -> bool {
    *v == 0
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RegisteredSeamDto {
    pub plugin_id: String,
    pub plugin_name: String,
    pub generation: u64,
    /// `"tools" | "prompt-sections" | "importer" | "exporter" | "webhook-trigger"`
    pub seam: String,
    pub key: String,
    pub label: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct MiddlewareChainEntryDto {
    /// `"agent/pre-step" | "tools/pre-execute" | "tools/post-execute" | "agent/turn-stopping"`
    pub stage: String,
    pub plugin_id: String,
    pub plugin_name: String,
    pub generation: u64,
    pub priority: i32,
    pub active: bool,
    #[serde(default)]
    pub capped: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RuntimeInspectResult {
    pub runtime: String,
    pub abi_supported: Vec<i32>,
    pub plugins: Vec<RuntimePluginInspectDto>,
    #[serde(default)]
    pub seams: Vec<RegisteredSeamDto>,
    #[serde(default)]
    pub middleware_chains: Vec<MiddlewareChainEntryDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_preset_id: Option<String>,
    #[serde(default)]
    pub profile_warnings: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PluginDocSummaryDto {
    pub id: String,
    pub name: String,
    pub description: String,
    pub has_readme: bool,
    #[serde(default)]
    pub topics: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PluginDocsListResult {
    pub plugins: Vec<PluginDocSummaryDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PluginDocsReadParams {
    pub id: String,
    #[serde(default)]
    pub topic: Option<String>,
    #[serde(default)]
    pub outline: bool,
    #[serde(default)]
    pub section: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PluginDocHeadingDto {
    pub level: u8,
    pub title: String,
    pub line: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PluginDocsReadResult {
    pub id: String,
    pub topic: String,
    pub title: String,
    pub content: String,
    #[serde(default)]
    pub outline: Vec<PluginDocHeadingDto>,
}

// ---- Plugin Kernel Stage 4: Layered Profiles, switchedTools & Agent Presets --------------------

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentPresetDto {
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<super::AgentMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes_access: Option<bool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub toolsets: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prompt_sections: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub middleware: Vec<String>,
    /// `"builtin" | "notebook" | "device" | "session"`
    #[serde(default)]
    pub source: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PluginProfileLayerSummaryDto {
    /// `"builtin" | "notebook" | "device" | "session"`
    pub layer: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    #[serde(default)]
    pub plugin_overrides: BTreeMap<String, bool>,
    #[serde(default)]
    pub toolset_overrides: BTreeMap<String, bool>,
    #[serde(default)]
    pub preset_ids: Vec<String>,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EffectivePluginEntryDto {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub built_in: bool,
    pub approved: bool,
    /// `"builtin" | "notebook" | "device" | "session" | "veto"`
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locked_reason: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EffectiveToolsetEntryDto {
    /// Canonical key: `"<plugin_id>:<toolset_id>"`.
    pub key: String,
    pub plugin_id: String,
    pub toolset_id: String,
    pub label: String,
    pub enabled: bool,
    /// `"builtin" | "notebook" | "preset" | "device" | "project" | "thread" | "session" | "veto"`
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locked_reason: Option<String>,
    #[serde(default)]
    pub tools: Vec<PluginManifestToolDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PluginsProfileScopeParams {
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub thread_id: Option<String>,
    #[serde(default)]
    pub preset_id: Option<String>,
    #[serde(default)]
    pub notes_access: Option<bool>,
    #[serde(default)]
    pub read_only: Option<bool>,
    #[serde(default)]
    pub restricted_mode: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ResolvedPluginProfileDto {
    pub layers: Vec<PluginProfileLayerSummaryDto>,
    pub effective_plugins: Vec<EffectivePluginEntryDto>,
    pub effective_toolsets: Vec<EffectiveToolsetEntryDto>,
    pub presets: Vec<AgentPresetDto>,
    pub seams: Vec<RegisteredSeamDto>,
    pub middleware: Vec<MiddlewareChainEntryDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_preset_id: Option<String>,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PluginsProfileDevicePatchParams {
    /// Per-plugin device override (`Some(true/false)` sets override, `None` clears to inherit).
    #[serde(default)]
    pub plugins: Option<BTreeMap<String, Option<bool>>>,
    /// Global device-level toolset overrides (`"<plugin_id>:<toolset_id>" -> Some(bool) | None`).
    #[serde(default)]
    pub toolsets: Option<BTreeMap<String, Option<bool>>>,
    /// Optional project identifier for `project_toolsets`.
    #[serde(default)]
    pub project_id: Option<String>,
    /// Project-scoped toolset overrides applied to `project_id`.
    #[serde(default)]
    pub project_toolsets: Option<BTreeMap<String, Option<bool>>>,
    /// Scope used to resolve the returned profile snapshot.
    #[serde(default)]
    pub scope: Option<PluginsProfileScopeParams>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PluginsToolsetsSetParams {
    /// `"global" | "notebook" | "project" | "thread"`
    pub scope: String,
    #[serde(default)]
    pub scope_id: Option<String>,
    /// Canonical toolset key `"<plugin_id>:<toolset_id>"`.
    pub toolset_key: String,
    /// `Some(true)` = enable, `Some(false)` = disable, `None` = clear override (inherit).
    #[serde(default)]
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PluginsToolsetsSetResult {
    pub profile: ResolvedPluginProfileDto,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentsPresetsListResult {
    pub presets: Vec<AgentPresetDto>,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentsPresetSaveParams {
    /// `"device" | "notebook"`
    pub scope: String,
    pub preset: AgentPresetDto,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentsPresetDeleteParams {
    pub id: String,
    /// `"device" | "notebook"`
    pub scope: String,
}
