//! Bootstrap, theme responses, vault management, folder tree, command palette, tabs, and quick-capture/open-ref payloads.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::settings::{default_dark_surface, default_interface_scale, default_light_surface};
use super::{
    AccentName, NavigateTarget, OutlineStyle, PlatformKind, ThemeMode, UiDensity, UiLanguage,
};

// ---- Bootstrap, Theme & Vault -------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RecentVault {
    pub name: String,
    pub path: String,
    pub last_opened: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub available: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VaultStatus {
    pub open: bool,
    pub path: String,
    pub name: String,
    pub page_count: usize,
    pub recent_vaults: Vec<RecentVault>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_docs_vault: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_vault_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BootstrapResult {
    pub platform: PlatformKind,
    pub language: UiLanguage,
    pub theme_css_vars: BTreeMap<String, String>,
    pub dark: bool,
    pub new_look: bool,
    pub accent: AccentName,
    pub outline_style: OutlineStyle,
    pub reduce_motion: bool,
    #[serde(default)]
    pub theme_mode: ThemeMode,
    #[serde(default)]
    pub custom_accent: String,
    #[serde(default = "default_light_surface")]
    pub light_surface: String,
    #[serde(default = "default_dark_surface")]
    pub dark_surface: String,
    #[serde(default = "default_interface_scale")]
    pub interface_scale: i32,
    #[serde(default)]
    pub density: UiDensity,
    #[serde(default)]
    pub ui_font: String,
    #[serde(default)]
    pub reading_font: String,
    #[serde(default)]
    pub mono_font: String,
    pub vault_path: String,
    pub vault_name: String,
    pub recent_vaults: Vec<RecentVault>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_docs_vault: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_vault_path: Option<String>,
    /// Today's journal page is encrypted. Also said by a locked app: a window that takes a text for
    /// today before the unlock does not put it on the disk then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub today_encrypted: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ThemeGetCssVariablesParams {
    #[serde(default)]
    pub dark: Option<bool>,
    #[serde(default)]
    pub new_look: Option<bool>,
    #[serde(default)]
    pub accent: Option<AccentName>,
    #[serde(default)]
    pub custom_accent: Option<String>,
    #[serde(default)]
    pub light_surface: Option<String>,
    #[serde(default)]
    pub dark_surface: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AppearanceParams {
    #[serde(default)]
    pub dark: Option<bool>,
    #[serde(default)]
    pub theme_mode: Option<ThemeMode>,
    #[serde(default)]
    pub new_look: Option<bool>,
    #[serde(default)]
    pub accent: Option<AccentName>,
    #[serde(default)]
    pub custom_accent: Option<String>,
    #[serde(default)]
    pub light_surface: Option<String>,
    #[serde(default)]
    pub dark_surface: Option<String>,
    #[serde(default)]
    pub outline_style: Option<OutlineStyle>,
    #[serde(default)]
    pub reduce_motion: Option<bool>,
    #[serde(default)]
    pub interface_scale: Option<i32>,
    #[serde(default)]
    pub density: Option<UiDensity>,
    #[serde(default)]
    pub ui_font: Option<String>,
    #[serde(default)]
    pub reading_font: Option<String>,
    #[serde(default)]
    pub mono_font: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ThemeResponse {
    pub css_vars: BTreeMap<String, String>,
    pub dark: bool,
    pub new_look: bool,
    pub accent: AccentName,
    pub outline_style: OutlineStyle,
    pub reduce_motion: bool,
    #[serde(default)]
    pub theme_mode: ThemeMode,
    #[serde(default)]
    pub custom_accent: String,
    #[serde(default = "default_light_surface")]
    pub light_surface: String,
    #[serde(default = "default_dark_surface")]
    pub dark_surface: String,
    #[serde(default = "default_interface_scale")]
    pub interface_scale: i32,
    #[serde(default)]
    pub density: UiDensity,
    #[serde(default)]
    pub ui_font: String,
    #[serde(default)]
    pub reading_font: String,
    #[serde(default)]
    pub mono_font: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_contrast: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VaultOpenParams {
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VaultCreateParams {
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VaultCloseResult {
    pub closed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VaultDeleteParams {
    pub path: String,
    #[serde(default)]
    pub delete_files: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VaultDeleteResult {
    pub deleted_path: String,
    pub files_deleted: bool,
    pub status: VaultStatus,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VaultOpenDocsParams {
    #[serde(default)]
    pub toggle: bool,
    #[serde(default)]
    pub language: Option<UiLanguage>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VaultDocsResult {
    pub is_docs_vault: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub welcome_page_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_vault_path: Option<String>,
    pub status: VaultStatus,
}

// ---- Tree ---------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum SystemFolderKind {
    Journals,
    Templates,
    Pages,
}

/// Kind of file shown in the sidebar file tree (`tree.list`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum TreeFileKind {
    Canvas,
    Base,
    Pdf,
    Excalidraw,
    Attachment,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TreePageRef {
    pub id: String,
    pub title: String,
    pub folder_id: String,
    pub folder_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favorite: Option<bool>,
    pub open_tasks: usize,
    pub overdue_tasks: usize,
    pub updated_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_journal: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encrypted: Option<bool>,
    /// Present for non-note file types shown when `showAllFileTypes` is enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_kind: Option<TreeFileKind>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TreeFolder {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_kind: Option<SystemFolderKind>,
    pub page_count: usize,
    pub pages: Vec<TreePageRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TreeListResult {
    pub folders: Vec<TreeFolder>,
    pub favorites: Vec<TreePageRef>,
    pub recent: Vec<TreePageRef>,
    pub total_pages: usize,
    pub open_tasks: usize,
    pub overdue_tasks: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FolderCreateParams {
    pub name: String,
    #[serde(default)]
    pub parent_folder_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FolderCreateResult {
    pub folder_id: String,
    pub folder_name: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FolderRenameParams {
    pub folder_id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FolderMoveParams {
    pub folder_id: String,
    pub target_folder_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FolderRelocateResult {
    pub old_path: String,
    pub path: String,
    pub folder_id: String,
    pub folder_name: String,
    pub rewritten: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_utf8: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FolderDeleteParams {
    pub folder_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FolderDeleteResult {
    pub deleted: bool,
    pub path: String,
    pub trash_path: String,
}

// ---- Commands & Tabs ----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum CommandGroup {
    Recent,
    GoTo,
    Create,
    Appearance,
    Actions,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CommandEntry {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub group: CommandGroup,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortcut: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keywords: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accepts_argument: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CommandsListParams {
    #[serde(default)]
    pub query: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CommandsListResult {
    pub commands: Vec<CommandEntry>,
    pub recent_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CommandsRunParams {
    pub command_id: String,
    #[serde(default)]
    pub argument: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CommandRunResult {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub navigate: Option<NavigateTarget>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TabItem {
    pub id: String,
    pub title: String,
    pub target: NavigateTarget,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TabsState {
    pub tabs: Vec<TabItem>,
    pub active_tab_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TabsOpenParams {
    pub target: NavigateTarget,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub activate: Option<bool>,
    #[serde(default)]
    pub replace: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TabIdParams {
    pub tab_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TabsPinParams {
    pub tab_id: String,
    pub pinned: bool,
}

/// Outcome of quick-capturing a line into today's journal (used by desktop remote control).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct QuickCaptureResult {
    pub kind: String,
    pub text: String,
    pub date: String,
    pub time: String,
    pub when: String,
    pub line: usize,
    pub path: String,
}

/// Resolved target of an `open` reference (page path/title/alias, `today`, date, or block ref).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ResolvedOpenRef {
    /// `"journal"` or `"page"`.
    pub view: String,
    pub path: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<String>,
}
