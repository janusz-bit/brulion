//! Typed JSON-RPC request/response payloads and `ShellEvent` notifications (`camelCase` fields,
//! exact enum tags) for every RPC method of the typed table in `crate::methods`. The frontend's
//! TypeScript types (`web/src/rpc/protocol.generated.ts`) are generated from these types by
//! `brulion-rpc-tsgen` through their JSON Schema (the `schema` feature derives
//! `schemars::JsonSchema` on each; docs/TAURI.md, "The RPC contract").
//!
//! **Text positions:** every character offset, cursor, column, or span exchanged over JSON-RPC
//! (`SplitBlock::offset`, `EditorInputRuleParams`/`EditorInputRuleResult`, `SpellMarkDto`,
//! `InlineEncryptedSpanDto`, `EncryptionEncryptInlineParams`, `TemplatesInsertResult::cursor_offset`,
//! and `VimFeedParams`/`VimFeedResult`/`VimPositionDto`) is measured in **UTF-16 code units** of
//! the string held by the web frontend and converted to/from internal UTF-8 byte offsets at the
//! RPC boundary (`crate::utf16`).

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

pub use crate::methods::{
    PayloadSchema, RPC_METHODS, RpcMethod, RpcMethodVisitor, rpc_method, visit_rpc_methods,
};

/// The params of a method that takes none: any JSON object (or `null`) is accepted and ignored.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct NoParams {}

// ---- Structured RPC error -----------------------------------------------------------------------

/// Structured error returned by [`crate::AppShell::handle_rpc`] and
/// [`crate::AppShell::handle_rpc_json`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RpcError {
    pub code: String,
    pub message: String,
    /// With code `conflict` (a `page.write` whose `baseContent` is no longer the note's text, a
    /// `page.unappend` whose appended text was changed, a property or a table cell that is no
    /// longer the one the change was made from): the note as it is now, so the caller can show
    /// it and diff again instead of writing over it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflict: Option<PageConflict>,
}

/// The note's current text, carried by an [`RpcError`] with code `conflict`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageConflict {
    pub page_id: String,
    pub current_content: String,
}

impl RpcError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            conflict: None,
        }
    }

    /// The note at `page_id` is no longer what the caller based its write on.
    pub fn page_conflict(
        page_id: impl Into<String>,
        current_content: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code: "conflict".to_owned(),
            message: message.into(),
            conflict: Some(PageConflict {
                page_id: page_id.into(),
                current_content: current_content.into(),
            }),
        }
    }

    pub fn unknown_method(method: &str) -> Self {
        Self::new(
            "unknown_method",
            format!("Unsupported RPC method: {method}"),
        )
    }

    pub fn invalid_params(detail: impl Into<String>) -> Self {
        Self::new("invalid_params", detail)
    }

    pub fn vault_not_open() -> Self {
        Self::new("vault_not_open", "No vault is currently open")
    }

    pub fn vault_not_found(path: &str) -> Self {
        Self::new("vault_not_found", format!("Vault folder not found: {path}"))
    }

    /// The call is about a note of a notebook that is not the open one.
    pub fn other_vault() -> Self {
        Self::new(
            "other_vault",
            "The notebook this note is in is not open: nothing was written",
        )
    }

    pub fn not_found(what: impl Into<String>) -> Self {
        Self::new("not_found", what)
    }

    pub fn io(detail: impl Into<String>) -> Self {
        Self::new("io_error", detail)
    }

    pub fn internal(detail: impl Into<String>) -> Self {
        Self::new("internal_error", detail)
    }

    pub fn locked(detail: impl Into<String>) -> Self {
        Self::new("locked", detail)
    }
}

impl fmt::Display for RpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for RpcError {}

// ---- Primitives & Enums -------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum PlatformKind {
    #[default]
    Linux,
    Macos,
    Windows,
    Android,
    Ios,
    Web,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum UiLanguage {
    #[default]
    Pl,
    En,
    De,
}

impl UiLanguage {
    pub fn to_dates_locale(self) -> brulion_dates::UiLocale {
        match self {
            Self::Pl => brulion_dates::UiLocale::Polish,
            Self::En => brulion_dates::UiLocale::English,
            Self::De => brulion_dates::UiLocale::German,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum AccentName {
    #[default]
    Coral,
    Red,
    Blue,
    Green,
    Teal,
    Violet,
    Graphite,
    Custom,
}

impl AccentName {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Coral => "coral",
            Self::Red => "red",
            Self::Blue => "blue",
            Self::Green => "green",
            Self::Teal => "teal",
            Self::Violet => "violet",
            Self::Graphite => "graphite",
            Self::Custom => "custom",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum UiDensity {
    Compact,
    #[default]
    Comfortable,
    Spacious,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum ScreenSecurityMode {
    #[default]
    Off,
    WhileLocked,
    Always,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum OutlineStyle {
    #[default]
    Dots,
    Lines,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum NoteMode {
    #[default]
    Outline,
    Document,
}

impl From<NoteMode> for brulion_markdown::NoteMode {
    fn from(mode: NoteMode) -> Self {
        match mode {
            NoteMode::Outline => brulion_markdown::NoteMode::Outline,
            NoteMode::Document => brulion_markdown::NoteMode::Document,
        }
    }
}

impl From<brulion_markdown::NoteMode> for NoteMode {
    fn from(mode: brulion_markdown::NoteMode) -> Self {
        match mode {
            brulion_markdown::NoteMode::Outline => NoteMode::Outline,
            brulion_markdown::NoteMode::Document => NoteMode::Document,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum DestinationKind {
    #[default]
    Journal,
    Calendar,
    Tasks,
    Flashcards,
    Habits,
    Gym,
    Canvas,
    Bases,
    AllPages,
    Tags,
    Graph,
    Search,
    Attachments,
    Agents,
    Projects,
    Extensions,
    Extension,
    Settings,
    Page,
    Pdf,
    WebViewer,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct NavigateTarget {
    pub destination: DestinationKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extension_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_target: Option<Box<NavigateTarget>>,
}

impl NavigateTarget {
    pub fn destination(destination: DestinationKind) -> Self {
        Self {
            destination,
            page_id: None,
            block_id: None,
            thread_id: None,
            project: None,
            tag: None,
            date: None,
            canvas_id: None,
            base_id: None,
            file_path: None,
            url: None,
            extension_id: None,
            view_id: None,
            origin_title: None,
            origin_target: None,
        }
    }

    pub fn page(page_id: impl Into<String>) -> Self {
        Self {
            destination: DestinationKind::Page,
            page_id: Some(page_id.into()),
            block_id: None,
            thread_id: None,
            project: None,
            tag: None,
            date: None,
            canvas_id: None,
            base_id: None,
            file_path: None,
            url: None,
            extension_id: None,
            view_id: None,
            origin_title: None,
            origin_target: None,
        }
    }
}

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

// ---- Editor Blocks & Journal --------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum MarginTickKind {
    Reminder,
    Overdue,
    Agent,
    Conflict,
    Edit,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct MarginTick {
    pub kind: MarginTickKind,
    pub label: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum EditorBlockKind {
    ListItem,
    Paragraph,
    Heading,
    Code,
    Table,
    Quote,
    Callout,
    Rule,
    Html,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorBlock {
    pub id: String,
    pub indent: u32,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<EditorBlockKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list_marker: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collapsed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden_count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_children: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_task: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overdue: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub links: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticks: Option<Vec<MarginTick>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_status: Option<String>,
    /// A task's words as the task list says them (`TaskItem::text`): `text` without the metadata,
    /// which only the Markdown parser can tell apart. It says whether a listed task is still the
    /// one on this line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_iso: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled_iso: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_iso: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurrence: Option<String>,
    // The chips' words, in the UI's language: the rule of `recurrence` ("co tydzień w
    // poniedziałek") and the task's done and cancelled dates as the other chips say dates
    // ("wczoraj", "pt 4 gru").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurrence_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancelled_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminder_iso: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminder_time: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminder_alarm: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depends_on: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct UpcomingReminder {
    pub id: String,
    pub title: String,
    pub time: String,
    pub countdown: String,
    pub is_alarm: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RemindersSnoozeParams {
    pub page_id: String,
    pub line: usize,
    pub minutes: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RemindersSnoozeResult {
    pub snoozed: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RemindersDismissMissedParams {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RemindersDismissMissedResult {
    pub dismissed: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TodaySummary {
    pub date: String,
    pub next_alarm: Option<UpcomingReminder>,
    pub overdue_count: usize,
    pub waiting_agents_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JournalDay {
    pub date: String,
    pub page_id: String,
    pub heading: String,
    pub short_date: String,
    pub is_today: bool,
    pub blocks: Vec<EditorBlock>,
    /// The day's page is encrypted: `blocks` is empty, also while the page is unlocked, and the
    /// text is shown and changed on the page `page_id` only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encrypted: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JournalListParams {
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub before_date: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JournalListResult {
    pub days: Vec<JournalDay>,
    pub total_days_with_notes: usize,
    pub today_summary: TodaySummary,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JournalDayPageParams {
    /// The day, `YYYY-MM-DD`.
    pub date: String,
}

/// Where a day's note is, or will be once the day is written in (`journal.dayPage`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JournalDayPageResult {
    pub date: String,
    /// The day's page: its note's path (also under another name the journal folder accepts), or
    /// for a day without a note the path its first change will write.
    pub page_id: String,
    /// The day has a note.
    pub exists: bool,
}

// ---- Pages & Properties -------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageProperty {
    pub key: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageDetail {
    pub id: String,
    pub title: String,
    pub folder_id: String,
    pub folder_name: String,
    pub mode: NoteMode,
    pub favorite: bool,
    pub updated_at: String,
    pub properties: Vec<PageProperty>,
    pub tags: Vec<String>,
    pub blocks: Vec<EditorBlock>,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encrypted: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unlocked: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encryption_hint: Option<String>,
    /// `true` for a journal day that has no note yet: `content` and `blocks` are what the day
    /// starts with (the journal template, or nothing), and the first change writes its file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unwritten: Option<bool>,
    /// `true` when `page.create` made nothing: the answer is a note that was already there, its
    /// name differing from the asked one only in letter case. A caller with content for a new
    /// note must not write it over this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub existing: Option<bool>,
    /// The notebook the note was read from: another one may have a note with the same `id`
    /// (`PageWriteParams::vault_path`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BacklinkItem {
    pub page_id: String,
    pub page_title: String,
    pub block_id: String,
    pub snippet: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageBacklinksResult {
    pub linked: Vec<BacklinkItem>,
    pub unlinked: Vec<BacklinkItem>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outgoing: Vec<BacklinkItem>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outgoing_unlinked: Vec<BacklinkItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct OutlineHeading {
    pub id: String,
    pub level: u8,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageOutlineResult {
    pub items: Vec<OutlineHeading>,
}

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
    pub footnotes: Vec<PageFootnoteDto>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub x_embeds: Vec<RichXEmbedBlock>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub youtube_embeds: Vec<RichYouTubeEmbedBlock>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageIdParams {
    pub page_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageWriteParams {
    pub page_id: String,
    pub content: String,
    #[serde(default)]
    pub title: Option<String>,
    /// Compare-and-swap: the note's text the new `content` was made from (as `page.read` gave
    /// it). When the note no longer reads as this (line endings aside), nothing is written and
    /// the call fails with code `conflict`, carrying the current text. Left out, the write is
    /// unconditional.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_content: Option<String>,
    /// The notebook the note was read from (`PageDetail::vault_path`). When another one is open,
    /// nothing is written and the call fails with code `other_vault`: a window may still hold a
    /// text of the notebook that was open before, whose notes have the same names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault_path: Option<String>,
}

/// How `page.append` separates the appended text from the note's last line.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum PageAppendSeparator {
    /// A blank line: the text becomes a paragraph (or block) of its own.
    #[default]
    BlankLine,
    /// A line break: the text continues a list (a journal day's bullets). A template's empty
    /// last bullet ("- ") is filled instead of left above it.
    Line,
}

/// `page.append`: adds `text` at the end of the note, reading and writing it in one step of the
/// backend, so nothing typed into the note in the meantime is lost.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageAppendParams {
    pub page_id: String,
    pub text: String,
    #[serde(default)]
    pub separator: PageAppendSeparator,
}

/// What `page.unappend` needs to take one `page.append` back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageAppendUndo {
    pub page_id: String,
    /// The exact text the append added at the end of the note (separator and line endings
    /// included).
    pub appended: String,
    /// What the append took off the end of the note to put it there (trailing blank lines, a
    /// template's empty last bullet).
    #[serde(default)]
    pub replaced: String,
    /// When the note was made for the appended text: its text before, so that the undo deletes
    /// the note again when that is all that is left (a journal day goes back to having no
    /// note). Left out, the undo only takes the text out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete_if_restored_to: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageAppendResult {
    pub page: PageDetail,
    /// The note had no file and the append made it (a journal day's first note).
    pub created: bool,
    /// Pass to `page.unappend` to take the appended text out again.
    pub undo: PageAppendUndo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageUnappendResult {
    pub page_id: String,
    /// The note was made for the appended text and nothing else was left: it is deleted.
    pub deleted: bool,
    /// The note after the appended text was taken out (absent when it was deleted).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<PageDetail>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageCreateParams {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub folder_id: Option<String>,
    #[serde(default)]
    pub mode: Option<NoteMode>,
}

/// `page.followLink`: a clicked `[[target]]` written in `from_page_id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageFollowLinkParams {
    /// The link target as written (`Dom`, `Projekty/Dom`, `Dom#Kuchnia`, `Dom|alias`, a date).
    pub target: String,
    /// The note the link is written in (relative targets resolve against its folder).
    #[serde(default)]
    pub from_page_id: Option<String>,
}

/// The note a followed link opens: the one it resolves to, or the new empty one created for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageFollowLinkResult {
    pub page_id: String,
    pub title: String,
    /// The note did not exist and was created (empty, or a journal day from its template).
    pub created: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageRenameParams {
    pub page_id: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageMoveParams {
    pub page_id: String,
    pub folder_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageDeleteResult {
    pub deleted: bool,
    pub page_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageToggleFavoriteResult {
    pub page_id: String,
    pub favorite: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageSetPropertyParams {
    pub page_id: String,
    pub key: String,
    pub value: String,
    #[serde(default)]
    pub value_type: Option<String>,
    /// The property's value (`PageProperty::value`) that `value` was made from. When the note
    /// holds another one by now, nothing is written and the call fails with code `conflict`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_value: Option<String>,
    /// Adds a property and never changes one that is there: when the note has one of this name,
    /// nothing is written and the call fails with code `exists`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub only_new: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageDeletePropertyParams {
    pub page_id: String,
    pub key: String,
    /// The value the caller deletes. When the note holds another one by now, the property stays
    /// and the call fails with code `conflict`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_value: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PagePropertiesResult {
    pub properties: Vec<PageProperty>,
    /// The note is encrypted and its time was over a moment ago: the change is saved, and
    /// `properties` is empty.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
}

// ---- Editor Commands ----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum MoveDirection {
    Up,
    Down,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum EditorCommand {
    #[serde(rename_all = "camelCase")]
    AppendBlock {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        indent: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        is_task: Option<bool>,
        /// Markdown pasted into the new block, in the same command (one undo step): the add-a-block
        /// row's paste.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        paste: Option<BlockPaste>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        instead_of: Option<ReplacedBlock>,
    },
    #[serde(rename_all = "camelCase")]
    UpdateBlock {
        block_id: String,
        text: String,
        /// The block's text as the editor showed it when the typing began. A block that reads
        /// otherwise by now — changed by another program, a sync, another window — is not
        /// written over: it stays as it is, `text` goes into a new block right below it, and the
        /// result names that block (`draftKeptAs`).
        ///
        /// An editor that still shows the text it saved last, with a marker the note has taken for
        /// the block's own (`- [ ] kup` reads "kup"), gives that text: `text` then replaces it with
        /// its markers, also where the last save went into a block beside this one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base_text: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    ToggleBlockFold {
        block_id: String,
    },
    #[serde(rename_all = "camelCase")]
    ToggleBlockTask {
        block_id: String,
    },
    #[serde(rename_all = "camelCase")]
    SetMode {
        mode: NoteMode,
    },
    #[serde(rename_all = "camelCase")]
    ReplaceSource {
        source: String,
    },
    #[serde(rename_all = "camelCase")]
    InsertBlockAfter {
        after_block_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        indent: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        is_task: Option<bool>,
        /// As `appendBlock`'s `paste`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        paste: Option<BlockPaste>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        instead_of: Option<ReplacedBlock>,
    },
    /// A new block right above `beforeBlockId` (at its depth unless `indent` says another), in one
    /// undo step: `insertBlockAfter` and a move up over the block, as Vim's `O` needs. The block
    /// itself stays as it is (id, children, fold).
    #[serde(rename_all = "camelCase")]
    InsertBlockBefore {
        before_block_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        indent: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        is_task: Option<bool>,
    },
    /// Markdown pasted into a block being edited (a converted `text/html` paste): `text` is the
    /// block's text as the editor holds it (its draft, as for `updateBlock`) and `markdown` goes
    /// over `from..to` of it (UTF-16 code units, after any task marker). One list item brings its
    /// text, not a second marker; several blocks become blocks after this one (the first joins
    /// the text before the caret, relative nesting kept, the text after the caret goes to the end
    /// of the last one). One undo step; the result's `focus` says where the caret goes.
    #[serde(rename_all = "camelCase")]
    PasteMarkdown {
        block_id: String,
        /// As `updateBlock`'s `baseText`: a block changed meanwhile is not written over, the
        /// paste goes into a new block below it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base_text: Option<String>,
        text: String,
        from: usize,
        to: usize,
        markdown: String,
        /// The clipboard's own text, not the Markdown of converted HTML: a single list item
        /// behind other text keeps its dash (`Temp: - 5 degrees`), as it is only a marker where
        /// the block starts.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        plain: Option<bool>,
    },
    #[serde(rename_all = "camelCase")]
    SplitBlock {
        block_id: String,
        /// Split position in UTF-16 code units relative to the block's display text (after any task marker).
        offset: usize,
    },
    #[serde(rename_all = "camelCase")]
    MergeWithPrevious {
        block_id: String,
    },
    #[serde(rename_all = "camelCase")]
    DeleteBlock {
        block_id: String,
    },
    #[serde(rename_all = "camelCase")]
    IndentBlock {
        block_id: String,
    },
    #[serde(rename_all = "camelCase")]
    OutdentBlock {
        block_id: String,
    },
    #[serde(rename_all = "camelCase")]
    MoveBlock {
        block_id: String,
        direction: MoveDirection,
    },
    #[serde(rename_all = "camelCase")]
    MoveBlockTo {
        block_id: String,
        target_gap: usize,
        target_depth: usize,
    },
    #[serde(rename_all = "camelCase")]
    MoveRange {
        first_block_id: String,
        last_block_id: String,
        target_gap: usize,
        target_depth: usize,
    },
    #[serde(rename_all = "camelCase")]
    RemoveRange {
        first_block_id: String,
        last_block_id: String,
    },
    #[serde(rename_all = "camelCase")]
    IndentRange {
        first_block_id: String,
        last_block_id: String,
    },
    #[serde(rename_all = "camelCase")]
    OutdentRange {
        first_block_id: String,
        last_block_id: String,
    },
    #[serde(rename_all = "camelCase")]
    SetTaskStatus {
        block_id: String,
        status: String,
    },
    #[serde(rename_all = "camelCase")]
    SetBlockPriority {
        block_id: String,
        priority: String,
    },
    #[serde(rename_all = "camelCase")]
    SetBlockDate {
        block_id: String,
        /// `"due"` | `"scheduled"` | `"start"` | `"reminder"` | `"recurrence"`
        kind: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        date: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        time: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        alarm: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        recurrence: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    SetBlockDependency {
        block_id: String,
        /// `"add"` | `"remove"`
        action: String,
        dependency_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_block_id: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    EnsureBlockId {
        block_id: String,
    },
    Undo,
    Redo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorOpenParams {
    pub page_id: String,
    #[serde(default)]
    pub mode: Option<NoteMode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorCommandParams {
    pub page_id: String,
    pub command: EditorCommand,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorStateResult {
    pub page_id: String,
    pub mode: NoteMode,
    pub blocks: Vec<EditorBlock>,
    pub source: String,
    /// After an `updateBlock` whose block had changed under the typing (`baseText`): the id of
    /// the new block that holds what was typed, right below the block left as it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft_kept_as: Option<String>,
    /// After a `pasteMarkdown` and after a command that makes a block (`appendBlock`,
    /// `insertBlockAfter`, `insertBlockBefore`): the block and caret (UTF-16 code units of its
    /// text) to edit next. After a `splitBlock` only when it put a line break into the block's code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<EditorFocus>,
    /// The note is encrypted and locked, so `blocks` and `source` are empty. After an
    /// `editor.command`: its time was over a moment ago, and the change is saved.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    /// After an `editor.command`: the blocks it made, took away or gave another text. A block that
    /// is otherwise in `blocks` than the window had it, and not here, was changed by somebody else
    /// (another program, another view of the page).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<BlockChange>,
}

/// What a command itself did to a block (`EditorStateResult::changes`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BlockChange {
    pub block_id: String,
    /// The block's `text` when the command came to it; none: the command made the block.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// Its `text` after the command; none: the command took the block away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
}

/// Markdown to paste into a block just made (`appendBlock`, `insertBlockAfter`): the rules of
/// `pasteMarkdown`, over the empty point `at` (UTF-16 code units of the block's `text`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BlockPaste {
    pub markdown: String,
    pub at: usize,
    /// As `pasteMarkdown`'s `plain`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plain: Option<bool>,
}

/// The block a new one is made instead of (`appendBlock`, `insertBlockAfter`): an "add a block" row
/// that was saved while it stayed open, and then moved in or out or made a task. It goes in the same
/// command, so the note has the row's text throughout, and one undo step brings the old block back.
/// Its children stay, one level up. A block that is gone already is no error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ReplacedBlock {
    pub block_id: String,
    /// Its `text` as the window has it. A block that reads otherwise by now stays, beside the new
    /// one: another program has written into it.
    pub reads: String,
}

/// A caret in a block's text as the editor shows it (after any task marker).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorFocus {
    pub block_id: String,
    /// UTF-16 code units.
    pub offset: usize,
}

// ---- Tasks --------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum TaskPriority {
    High,
    Medium,
    Low,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum TaskSectionKey {
    Overdue,
    Today,
    Tomorrow,
    ThisWeek,
    Later,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum TaskFilter {
    #[default]
    All,
    Overdue,
    Today,
    Reminder,
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum TaskStatusKind {
    #[default]
    Todo,
    Doing,
    Waiting,
    Done,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum TaskGroupBy {
    #[default]
    Date,
    Page,
    Priority,
    Tag,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum TaskSortBy {
    #[default]
    Due,
    Priority,
    Page,
    Status,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TaskItem {
    pub id: String,
    pub text: String,
    pub done: bool,
    #[serde(default)]
    pub status: TaskStatusKind,
    pub section: TaskSectionKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overdue: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminder_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminder_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminder_time: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminder_alarm: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurrence_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<TaskPriority>,
    pub tags: Vec<String>,
    pub page_id: String,
    pub page_title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clocked_seconds: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock_running: Option<bool>,
    /// The task's `🆔` (docs/SYNTAX.md "Dependencies"), when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dependency_id: Option<String>,
    /// The tasks it waits for, one per `⛔ id`, in the order written.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub depends_on: Vec<TaskDependencyRef>,
    /// Open, and waiting for a task that is not done or cancelled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked: Option<bool>,
    /// How many open tasks wait for this one (absent when none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocking_count: Option<usize>,
    /// Open, and waiting for an id no task carries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dependency_missing: Option<bool>,
    /// On a cycle of `⛔` ids through tasks that are not done or cancelled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dependency_cycle: Option<bool>,
}

/// How one `⛔ id` of a task stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum TaskDependencyState {
    /// A task carrying the `🆔` is not done or cancelled: it blocks.
    Open,
    /// The tasks carrying it are done or cancelled.
    Closed,
    /// No task carries the `🆔`.
    Missing,
}

/// One `⛔ id` of a task and the task it waits for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TaskDependencyRef {
    pub id: String,
    pub state: TaskDependencyState,
    /// The text of the task shown for the id (the first other open one, else the first other
    /// one), as the note writes it. Absent for a missing id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Its `TaskItem::id`, to select or open it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TaskSection {
    pub key: TaskSectionKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_range: Option<String>,
    pub items: Vec<TaskItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TaskPageOption {
    pub id: String,
    pub title: String,
    pub count: usize,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TaskCounts {
    pub all: usize,
    pub open: usize,
    pub overdue: usize,
    pub today: usize,
    pub reminder: usize,
    pub done: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksListParams {
    #[serde(default)]
    pub filter: Option<TaskFilter>,
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub statuses: Vec<TaskStatusKind>,
    #[serde(default)]
    pub priorities: Vec<TaskPriority>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub pages: Vec<String>,
    #[serde(default)]
    pub group_by: Option<TaskGroupBy>,
    #[serde(default)]
    pub sort_by: Option<TaskSortBy>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksListResult {
    pub sections: Vec<TaskSection>,
    pub counts: TaskCounts,
    #[serde(default)]
    pub available_tags: Vec<String>,
    #[serde(default)]
    pub available_pages: Vec<TaskPageOption>,
    #[serde(default)]
    pub query_text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum TaskClockAction {
    Start,
    Stop,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksUpdateParams {
    pub task_id: String,
    /// `Some("")` clears the due date; `Some("today"|"tomorrow"|"YYYY-MM-DD")` sets it.
    #[serde(default)]
    pub due: Option<String>,
    /// `Some("")` clears the scheduled date; `Some("YYYY-MM-DD")` sets it.
    #[serde(default)]
    pub scheduled: Option<String>,
    /// `Some("")` clears the reminder/alarm; `Some("HH:MM"|"YYYY-MM-DD HH:MM")` sets it.
    #[serde(default)]
    pub reminder: Option<String>,
    #[serde(default)]
    pub alarm: Option<bool>,
    #[serde(default)]
    pub status: Option<TaskStatusKind>,
    /// `"high" | "medium" | "low" | "none"`
    #[serde(default)]
    pub priority: Option<String>,
    #[serde(default)]
    pub clock_action: Option<TaskClockAction>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum TasksTimeRange {
    Today,
    #[default]
    Week,
    Month,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum TasksTimeGroup {
    #[default]
    Day,
    Page,
    Tag,
    Task,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksTimeSummaryParams {
    #[serde(default)]
    pub range: TasksTimeRange,
    #[serde(default)]
    pub group: TasksTimeGroup,
    #[serde(default)]
    pub filter: Option<TaskFilter>,
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub statuses: Vec<TaskStatusKind>,
    #[serde(default)]
    pub priorities: Vec<TaskPriority>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub pages: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksTimeRow {
    pub key: String,
    pub label: String,
    pub seconds: i64,
    pub duration: String,
    pub tasks: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksTimeSummaryResult {
    pub rows: Vec<TasksTimeRow>,
    pub total_seconds: i64,
    pub total_label: String,
    pub tasks: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SavedTaskQuery {
    pub id: String,
    pub name: String,
    pub query_text: String,
    #[serde(default)]
    pub filter: TaskFilter,
    #[serde(default)]
    pub search: String,
    #[serde(default)]
    pub statuses: Vec<TaskStatusKind>,
    #[serde(default)]
    pub priorities: Vec<TaskPriority>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub pages: Vec<String>,
    #[serde(default)]
    pub group_by: TaskGroupBy,
    #[serde(default)]
    pub sort_by: TaskSortBy,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksSavedQueriesResult {
    pub queries: Vec<SavedTaskQuery>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksSaveQueryParams {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub query_text: String,
    #[serde(default)]
    pub filter: TaskFilter,
    #[serde(default)]
    pub search: String,
    #[serde(default)]
    pub statuses: Vec<TaskStatusKind>,
    #[serde(default)]
    pub priorities: Vec<TaskPriority>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub pages: Vec<String>,
    #[serde(default)]
    pub group_by: TaskGroupBy,
    #[serde(default)]
    pub sort_by: TaskSortBy,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksDeleteQueryParams {
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksDeleteQueryResult {
    pub deleted: bool,
    pub queries: Vec<SavedTaskQuery>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksToggleParams {
    pub task_id: String,
    #[serde(default)]
    pub done: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TasksAddParams {
    pub text: String,
    #[serde(default)]
    pub due: Option<String>,
    #[serde(default)]
    pub reminder: Option<String>,
    #[serde(default)]
    pub alarm: bool,
    #[serde(default)]
    pub priority: Option<TaskPriority>,
    #[serde(default)]
    pub page_id: Option<String>,
    #[serde(default)]
    pub journal_date: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TaskMutationResult {
    pub task: TaskItem,
    pub counts: TaskCounts,
}

// ---- Calendar -----------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum CalendarViewMode {
    #[default]
    Month,
    Week,
    Day,
    Agenda,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum CalendarItemKind {
    Event,
    Task,
    Reminder,
    Alarm,
    Overdue,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CalendarItem {
    pub id: String,
    pub date: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    pub title: String,
    pub kind: CalendarItemKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_reminder: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_alarm: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CalendarRangeParams {
    pub start: String,
    pub end: String,
    #[serde(default)]
    pub view: Option<CalendarViewMode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CalendarRangeResult {
    pub start: String,
    pub end: String,
    pub today: String,
    pub items: Vec<CalendarItem>,
}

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

// ---- Sync, Agents & Settings --------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum SyncStateKind {
    Synced,
    Syncing,
    Conflict,
    Offline,
    #[default]
    Local,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    pub state: SyncStateKind,
    pub last_synced_at: String,
    pub conflict_count: usize,
    pub provider: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum AgentThreadState {
    #[default]
    Idle,
    Working,
    Waiting,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum AgentMode {
    #[default]
    Notes,
    Plan,
    Build,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum AgentPlanStepStatus {
    Pending,
    Active,
    Done,
    Waiting,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentPlanStep {
    pub id: String,
    pub label: String,
    pub status: AgentPlanStepStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum AgentApprovalDecisionKind {
    Once,
    Always,
    Reject,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentApproval {
    pub id: String,
    pub summary: String,
    pub reason: String,
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved: Option<AgentApprovalDecisionKind>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum AgentMessageRole {
    User,
    Assistant,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentProposedChange {
    pub id: String,
    pub page_id: String,
    pub title: String,
    /// `"edit"` or `"create"`
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub before: String,
    #[serde(default)]
    pub after: String,
    #[serde(default)]
    pub added_lines: usize,
    #[serde(default)]
    pub removed_lines: usize,
    #[serde(default)]
    pub summary: String,
    /// `"pending" | "applied" | "rejected"`
    #[serde(default)]
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentQuestionOption {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentQuestionCard {
    pub id: String,
    pub prompt: String,
    #[serde(default)]
    pub options: Vec<AgentQuestionOption>,
    #[serde(default)]
    pub allow_custom: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_option_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_answer: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentDrawingPreview {
    pub id: String,
    pub title: String,
    pub svg: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentMessage {
    pub id: String,
    pub role: AgentMessageRole,
    pub text: String,
    pub timestamp: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_log: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<Vec<AgentPlanStep>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval: Option<AgentApproval>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed_files: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposed_changes: Option<Vec<AgentProposedChange>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<AgentQuestionCard>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawings: Option<Vec<AgentDrawingPreview>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentThread {
    pub id: String,
    pub title: String,
    pub project: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub model: String,
    pub mode: AgentMode,
    pub state: AgentThreadState,
    pub updated_ago: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unread: Option<bool>,
    pub changed_files_count: usize,
    pub messages: Vec<AgentMessage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_thread_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fork_from_message_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_label: Option<String>,
    #[serde(default)]
    pub updated_at_ms: i64,
    /// Explicit flag controlling whether the ACP agent gets Brulion Notes MCP access
    /// (`Some(true)` in Notes mode or when toggled on in a T3Code project thread;
    /// `Some(false)` or `None` in pure T3Code mode).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes_access: Option<bool>,
    /// Stable ACP agent identifier (e.g. `"claude"`, `"codex"`, `"opencode"`, `"antigravity"`,
    /// `"gemini"`, or a custom agent id).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acp_agent_id: Option<String>,
    /// Persisted ACP session identifier from the agent for resuming sessions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acp_session_id: Option<String>,
    /// Isolated git worktree (or scratch folder) path bound to this thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_path: Option<String>,
    /// Execution environment mode: `"local"` | `"worktree"` | `"scratch"` | `"notes"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env_mode: Option<String>,
    /// Paired remote computer identifier when this thread runs remotely.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_device_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum LinkedDeviceKind {
    Desktop,
    Laptop,
    Phone,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct LinkedDevice {
    pub id: String,
    pub name: String,
    pub kind: LinkedDeviceKind,
    pub online: bool,
    pub running_count: usize,
    pub waiting_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentsListResult {
    pub threads: Vec<AgentThread>,
    pub waiting_count: usize,
    pub running_count: usize,
    pub devices: Vec<LinkedDevice>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentApprovalDecision {
    pub approval_id: String,
    pub decision: AgentApprovalDecisionKind,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentsSendParams {
    #[serde(default)]
    pub thread_id: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub mode: Option<AgentMode>,
    #[serde(default)]
    pub approval_decision: Option<AgentApprovalDecision>,
    #[serde(default)]
    pub notes_access: Option<bool>,
    #[serde(default)]
    pub acp_agent_id: Option<String>,
    #[serde(default)]
    pub acp_session_id: Option<String>,
    #[serde(default)]
    pub worktree_path: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub env_mode: Option<String>,
    #[serde(default)]
    pub target_device_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentsSendResult {
    pub thread: AgentThread,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentsForkParams {
    pub thread_id: String,
    #[serde(default)]
    pub from_message_id: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentsRenameParams {
    pub thread_id: String,
    pub title: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentsDeleteParams {
    pub thread_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentsDeleteResult {
    pub deleted: bool,
    pub thread_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentChangeStatusUpdate {
    pub message_id: String,
    pub change_id: String,
    /// `"applied" | "rejected" | "pending"`
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentQuestionAnswerUpdate {
    pub message_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub option_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_answer: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AgentsRecordTurnParams {
    #[serde(default)]
    pub thread_id: Option<String>,
    /// The user's message with this id leaves the thread: it was not sent, and is in its field again.
    #[serde(default)]
    pub withdraw_message_id: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub mode: Option<AgentMode>,
    #[serde(default)]
    pub user_message: Option<String>,
    #[serde(default)]
    pub assistant_message: Option<String>,
    #[serde(default)]
    pub thinking: Option<String>,
    #[serde(default)]
    pub work_log: Option<String>,
    #[serde(default)]
    pub changed_files: Option<Vec<String>>,
    #[serde(default)]
    pub proposed_changes: Option<Vec<AgentProposedChange>>,
    #[serde(default)]
    pub question: Option<AgentQuestionCard>,
    #[serde(default)]
    pub drawings: Option<Vec<AgentDrawingPreview>>,
    #[serde(default)]
    pub change_status_update: Option<AgentChangeStatusUpdate>,
    #[serde(default)]
    pub question_answer_update: Option<AgentQuestionAnswerUpdate>,
    #[serde(default)]
    pub notes_access: Option<bool>,
    #[serde(default)]
    pub acp_agent_id: Option<String>,
    #[serde(default)]
    pub acp_session_id: Option<String>,
    #[serde(default)]
    pub worktree_path: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub env_mode: Option<String>,
    #[serde(default)]
    pub target_device_id: Option<String>,
    #[serde(default)]
    pub parent_thread_id: Option<String>,
    #[serde(default)]
    pub fork_from_message_id: Option<String>,
    #[serde(default)]
    pub branch_label: Option<String>,
}

/// Default snooze duration offered by reminder notifications (minutes).
pub const DEFAULT_SNOOZE_MINUTES: i32 = 10;
/// Shortest allowed snooze duration (minutes).
pub const MIN_SNOOZE_MINUTES: i32 = 1;
/// Longest allowed snooze duration (minutes).
pub const MAX_SNOOZE_MINUTES: i32 = 120;

/// Default alarm ring duration before an unanswered alarm silences (minutes).
pub const DEFAULT_ALARM_RING_MINUTES: i32 = 10;
/// Shortest allowed alarm ring duration (minutes).
pub const MIN_ALARM_RING_MINUTES: i32 = 1;
/// Longest allowed alarm ring duration (minutes).
pub const MAX_ALARM_RING_MINUTES: i32 = 60;

/// Allowed periodic background reminder check intervals in minutes (`0` = off).
pub const BACKGROUND_CHECK_INTERVAL_CHOICES: [i32; 4] = [0, 15, 30, 60];
/// Default periodic background reminder check interval in minutes.
pub const DEFAULT_BACKGROUND_CHECK_MINUTES: i32 = 30;

/// Normalizes a background reminder check interval to the nearest choice in
/// [`BACKGROUND_CHECK_INTERVAL_CHOICES`] (ties go to the longer period; `<= 0` turns it off).
pub fn normalize_background_check_minutes(minutes: i32) -> i32 {
    if minutes <= 0 {
        return 0;
    }
    let mut best = BACKGROUND_CHECK_INTERVAL_CHOICES[1];
    let target = i64::from(minutes);
    for choice in BACKGROUND_CHECK_INTERVAL_CHOICES {
        if choice > 0 && i64::from(choice).abs_diff(target) <= i64::from(best).abs_diff(target) {
            best = choice;
        }
    }
    best
}

fn default_true() -> bool {
    true
}

fn default_snooze_minutes() -> i32 {
    DEFAULT_SNOOZE_MINUTES
}

fn default_alarm_ring_minutes() -> i32 {
    DEFAULT_ALARM_RING_MINUTES
}

fn default_background_check_minutes() -> i32 {
    DEFAULT_BACKGROUND_CHECK_MINUTES
}

/// How a reminder or alarm notification sounds (`brulion_app_notify::SoundMode`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum ReminderSoundMode {
    #[default]
    Default,
    Custom,
    Vibrate,
    Silent,
}

/// Device-local sound configuration for `⏰` reminders or `⏰!` alarms.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ReminderSoundConfig {
    #[serde(default)]
    pub mode: ReminderSoundMode,
    #[serde(default)]
    pub uri: String,
    #[serde(default)]
    pub title: String,
}

impl ReminderSoundConfig {
    /// Trims URI, simplifies whitespace in `title`, and downgrades `Custom` with an empty URI to
    /// `Default` (matching `brulion_app_notify::normalized_sound`).
    pub fn normalized(mut self) -> Self {
        self.uri = self.uri.trim().to_owned();
        self.title = brulion_qt::simplified(&self.title);
        if self.mode == ReminderSoundMode::Custom && self.uri.is_empty() {
            self.mode = ReminderSoundMode::Default;
        }
        self
    }
}

fn default_light_surface() -> String {
    "papier2".to_string()
}

fn default_dark_surface() -> String {
    "nocny2".to_string()
}

fn default_interface_scale() -> i32 {
    100
}

fn default_editor_font_size() -> i32 {
    15
}

fn default_editor_line_spacing() -> i32 {
    160
}

fn default_editor_width() -> String {
    "normal".to_string()
}

fn default_ocr_formats() -> Vec<String> {
    vec![
        "pdf".to_string(),
        "docx".to_string(),
        "pptx".to_string(),
        "odt".to_string(),
        "epub".to_string(),
        "xlsx".to_string(),
    ]
}

fn default_ocr_languages() -> String {
    "pol+eng".to_string()
}

fn default_semantic_model() -> String {
    "bge-small-en-v1.5-q4".to_string()
}

fn default_whisper_model() -> String {
    "small".to_string()
}

fn default_whisper_language() -> String {
    "auto".to_string()
}

fn default_encryption_key_timeout_minutes() -> i32 {
    5
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AppSettingsSnapshot {
    pub language: UiLanguage,
    pub dark: bool,
    pub new_look: bool,
    pub accent: AccentName,
    pub outline_style: OutlineStyle,
    pub reduce_motion: bool,
    pub default_note_mode: NoteMode,
    #[serde(default = "default_true")]
    pub reminders_enabled: bool,
    #[serde(default = "default_snooze_minutes")]
    pub snooze_minutes: i32,
    #[serde(default = "default_alarm_ring_minutes")]
    pub alarm_ring_minutes: i32,
    #[serde(default = "default_true")]
    pub notify_missed: bool,
    #[serde(default = "default_background_check_minutes")]
    pub background_check_minutes: i32,
    #[serde(default)]
    pub reminder_sound: ReminderSoundConfig,
    #[serde(default)]
    pub alarm_sound: ReminderSoundConfig,
    // Milestone 7: Themes, surfaces, typography & scale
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
    // Milestone 7: Editor settings
    #[serde(default)]
    pub editor_source_mode: bool,
    #[serde(default)]
    pub editor_font: String,
    #[serde(default = "default_editor_font_size")]
    pub editor_font_size: i32,
    #[serde(default = "default_editor_line_spacing")]
    pub editor_line_spacing: i32,
    #[serde(default = "default_editor_width")]
    pub editor_width: String,
    #[serde(default = "default_true")]
    pub task_status_history: bool,
    #[serde(default = "default_true")]
    pub word_count_shown: bool,
    #[serde(default)]
    pub typewriter_scrolling: bool,
    #[serde(default = "default_true")]
    pub picture_frames: bool,
    #[serde(default)]
    pub light_picture_backing: bool,
    #[serde(default = "default_true")]
    pub code_line_numbers: bool,
    // Off until the user consents: remote `https://` pictures in notes contact no server before
    // that (docs/SYNTAX.md §2). A persisted profile without the field stays off as well.
    #[serde(default)]
    pub web_pictures_shown: bool,
    // Off until the user opts in: embedded X posts and YouTube videos stay offline cards until
    // explicitly clicked or auto-loaded lazily when visible (docs/PRIVACY.md, docs/SYNTAX.md).
    #[serde(default)]
    pub auto_load_x_embeds: bool,
    #[serde(default, rename = "autoLoadYouTubeEmbeds")]
    pub auto_load_youtube_embeds: bool,
    #[serde(default)]
    pub properties_expanded: bool,
    #[serde(default)]
    pub vim_mode: bool,
    // Milestone 7: Attachment OCR, Semantic Search & Speech (Whisper)
    #[serde(default)]
    pub ocr_enabled: bool,
    #[serde(default = "default_ocr_formats")]
    pub ocr_formats: Vec<String>,
    #[serde(default = "default_ocr_languages")]
    pub ocr_languages: String,
    #[serde(default = "default_semantic_model")]
    pub semantic_model: String,
    #[serde(default = "default_true")]
    pub semantic_auto_index: bool,
    #[serde(default = "default_whisper_model")]
    pub whisper_model: String,
    #[serde(default = "default_whisper_language")]
    pub whisper_language: String,
    #[serde(default)]
    pub whisper_auto_transcribe: bool,
    #[serde(default)]
    pub whisper_live_dictation: bool,
    // Milestone 7: Extensions notifications
    #[serde(default = "default_true")]
    pub extension_notifications: bool,
    // Milestone 7: App Lock & Privacy
    #[serde(default)]
    pub biometric_unlock: bool,
    #[serde(default)]
    pub screen_security: ScreenSecurityMode,
    #[serde(default)]
    pub background_lock_minutes: i32,
    #[serde(default = "default_encryption_key_timeout_minutes")]
    pub encryption_key_timeout_minutes: i32,
    // Milestone 8: Android platform parity preferences
    #[serde(default = "default_android_share_target_mode")]
    pub android_share_target_mode: String,
    #[serde(default)]
    pub android_share_immediate: bool,
    #[serde(default = "default_true")]
    pub android_background_check_enabled: bool,
    #[serde(default = "default_android_background_check_minutes")]
    pub android_background_check_minutes: i32,
    #[serde(default = "default_true")]
    pub android_agent_service_enabled: bool,
    #[serde(default = "default_true")]
    pub android_native_spellcheck: bool,
    #[serde(default)]
    pub android_reminder_ringtone_uri: String,
    #[serde(default)]
    pub android_reminder_ringtone_title: String,
    #[serde(default)]
    pub android_alarm_ringtone_uri: String,
    #[serde(default)]
    pub android_alarm_ringtone_title: String,
    #[serde(default)]
    pub android_saf_tree_uri: String,
    #[serde(default)]
    pub android_saf_folder_name: String,
}

fn default_android_share_target_mode() -> String {
    "journal".into()
}

fn default_android_background_check_minutes() -> i32 {
    30
}

impl Default for AppSettingsSnapshot {
    fn default() -> Self {
        Self {
            language: UiLanguage::Pl,
            dark: true,
            new_look: true,
            accent: AccentName::Coral,
            outline_style: OutlineStyle::Dots,
            reduce_motion: false,
            default_note_mode: NoteMode::Outline,
            reminders_enabled: true,
            snooze_minutes: DEFAULT_SNOOZE_MINUTES,
            alarm_ring_minutes: DEFAULT_ALARM_RING_MINUTES,
            notify_missed: true,
            background_check_minutes: DEFAULT_BACKGROUND_CHECK_MINUTES,
            reminder_sound: ReminderSoundConfig::default(),
            alarm_sound: ReminderSoundConfig::default(),
            theme_mode: ThemeMode::System,
            custom_accent: String::new(),
            light_surface: default_light_surface(),
            dark_surface: default_dark_surface(),
            interface_scale: default_interface_scale(),
            density: UiDensity::Comfortable,
            ui_font: String::new(),
            reading_font: String::new(),
            mono_font: String::new(),
            editor_source_mode: false,
            editor_font: String::new(),
            editor_font_size: default_editor_font_size(),
            editor_line_spacing: default_editor_line_spacing(),
            editor_width: default_editor_width(),
            task_status_history: true,
            word_count_shown: true,
            typewriter_scrolling: false,
            picture_frames: true,
            light_picture_backing: false,
            code_line_numbers: true,
            web_pictures_shown: false,
            auto_load_x_embeds: false,
            auto_load_youtube_embeds: false,
            properties_expanded: false,
            vim_mode: false,
            ocr_enabled: false,
            ocr_formats: default_ocr_formats(),
            ocr_languages: default_ocr_languages(),
            semantic_model: default_semantic_model(),
            semantic_auto_index: true,
            whisper_model: default_whisper_model(),
            whisper_language: default_whisper_language(),
            whisper_auto_transcribe: false,
            whisper_live_dictation: false,
            extension_notifications: true,
            biometric_unlock: false,
            screen_security: ScreenSecurityMode::Off,
            background_lock_minutes: 0,
            encryption_key_timeout_minutes: default_encryption_key_timeout_minutes(),
            android_share_target_mode: default_android_share_target_mode(),
            android_share_immediate: false,
            android_background_check_enabled: true,
            android_background_check_minutes: default_android_background_check_minutes(),
            android_agent_service_enabled: true,
            android_native_spellcheck: true,
            android_reminder_ringtone_uri: String::new(),
            android_reminder_ringtone_title: String::new(),
            android_alarm_ringtone_uri: String::new(),
            android_alarm_ringtone_title: String::new(),
            android_saf_tree_uri: String::new(),
            android_saf_folder_name: String::new(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AppSettingsPatch {
    #[serde(default)]
    pub language: Option<UiLanguage>,
    #[serde(default)]
    pub dark: Option<bool>,
    #[serde(default)]
    pub new_look: Option<bool>,
    #[serde(default)]
    pub accent: Option<AccentName>,
    #[serde(default)]
    pub outline_style: Option<OutlineStyle>,
    #[serde(default)]
    pub reduce_motion: Option<bool>,
    #[serde(default)]
    pub default_note_mode: Option<NoteMode>,
    #[serde(default)]
    pub reminders_enabled: Option<bool>,
    #[serde(default)]
    pub snooze_minutes: Option<i32>,
    #[serde(default)]
    pub alarm_ring_minutes: Option<i32>,
    #[serde(default)]
    pub notify_missed: Option<bool>,
    #[serde(default)]
    pub background_check_minutes: Option<i32>,
    #[serde(default)]
    pub reminder_sound: Option<ReminderSoundConfig>,
    #[serde(default)]
    pub alarm_sound: Option<ReminderSoundConfig>,
    // Milestone 7: Themes, surfaces, typography & scale
    #[serde(default)]
    pub theme_mode: Option<ThemeMode>,
    #[serde(default)]
    pub custom_accent: Option<String>,
    #[serde(default)]
    pub light_surface: Option<String>,
    #[serde(default)]
    pub dark_surface: Option<String>,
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
    // Milestone 7: Editor settings
    #[serde(default)]
    pub editor_source_mode: Option<bool>,
    #[serde(default)]
    pub editor_font: Option<String>,
    #[serde(default)]
    pub editor_font_size: Option<i32>,
    #[serde(default)]
    pub editor_line_spacing: Option<i32>,
    #[serde(default)]
    pub editor_width: Option<String>,
    #[serde(default)]
    pub task_status_history: Option<bool>,
    #[serde(default)]
    pub word_count_shown: Option<bool>,
    #[serde(default)]
    pub typewriter_scrolling: Option<bool>,
    #[serde(default)]
    pub picture_frames: Option<bool>,
    #[serde(default)]
    pub light_picture_backing: Option<bool>,
    #[serde(default)]
    pub code_line_numbers: Option<bool>,
    #[serde(default)]
    pub web_pictures_shown: Option<bool>,
    #[serde(default)]
    pub auto_load_x_embeds: Option<bool>,
    #[serde(default, rename = "autoLoadYouTubeEmbeds")]
    pub auto_load_youtube_embeds: Option<bool>,
    #[serde(default)]
    pub properties_expanded: Option<bool>,
    #[serde(default)]
    pub vim_mode: Option<bool>,
    // Milestone 7: Attachment OCR, Semantic Search & Speech (Whisper)
    #[serde(default)]
    pub ocr_enabled: Option<bool>,
    #[serde(default)]
    pub ocr_formats: Option<Vec<String>>,
    #[serde(default)]
    pub ocr_languages: Option<String>,
    #[serde(default)]
    pub semantic_model: Option<String>,
    #[serde(default)]
    pub semantic_auto_index: Option<bool>,
    #[serde(default)]
    pub whisper_model: Option<String>,
    #[serde(default)]
    pub whisper_language: Option<String>,
    #[serde(default)]
    pub whisper_auto_transcribe: Option<bool>,
    #[serde(default)]
    pub whisper_live_dictation: Option<bool>,
    // Milestone 7: Extensions notifications
    #[serde(default)]
    pub extension_notifications: Option<bool>,
    // Milestone 7: App Lock & Privacy
    #[serde(default)]
    pub biometric_unlock: Option<bool>,
    #[serde(default)]
    pub screen_security: Option<ScreenSecurityMode>,
    #[serde(default)]
    pub background_lock_minutes: Option<i32>,
    #[serde(default)]
    pub encryption_key_timeout_minutes: Option<i32>,
    // Milestone 8: Android platform parity preferences
    #[serde(default)]
    pub android_share_target_mode: Option<String>,
    #[serde(default)]
    pub android_share_immediate: Option<bool>,
    #[serde(default)]
    pub android_background_check_enabled: Option<bool>,
    #[serde(default)]
    pub android_background_check_minutes: Option<i32>,
    #[serde(default)]
    pub android_agent_service_enabled: Option<bool>,
    #[serde(default)]
    pub android_native_spellcheck: Option<bool>,
    #[serde(default)]
    pub android_reminder_ringtone_uri: Option<String>,
    #[serde(default)]
    pub android_reminder_ringtone_title: Option<String>,
    #[serde(default)]
    pub android_alarm_ringtone_uri: Option<String>,
    #[serde(default)]
    pub android_alarm_ringtone_title: Option<String>,
    #[serde(default)]
    pub android_saf_tree_uri: Option<String>,
    #[serde(default)]
    pub android_saf_folder_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SettingsSetParams {
    pub patch: AppSettingsPatch,
}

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

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionAppOverlayDto {
    pub revision: u64,
    #[serde(default)]
    pub contributions: Vec<ExtensionContributionDto>,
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
pub struct BackupEntry {
    pub name: String,
    pub created_at: String,
    pub size_bytes: u64,
    pub complete: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum BackupIntervalKind {
    Off,
    #[default]
    Daily,
    Weekly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BackupsListResult {
    pub enabled: bool,
    pub folder: String,
    pub keep: i32,
    #[serde(default)]
    pub interval: BackupIntervalKind,
    #[serde(default = "default_true_bool")]
    pub skip_if_unchanged: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_backup_at: Option<String>,
    pub backups: Vec<BackupEntry>,
}

fn default_true_bool() -> bool {
    true
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BackupsSaveConfigParams {
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub interval: Option<BackupIntervalKind>,
    #[serde(default)]
    pub keep: Option<i32>,
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub skip_if_unchanged: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BackupsDeleteParams {
    pub backup_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BackupsDeleteResult {
    pub deleted: bool,
    pub list: BackupsListResult,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BackupsRunScheduledResult {
    pub decision: String,
    pub created: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup: Option<BackupEntry>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BackupsRestoreFromFileParams {
    pub file_path: String,
    #[serde(default)]
    pub dry_run: Option<bool>,
    #[serde(default)]
    pub allow_foreign_vault: Option<bool>,
    #[serde(default)]
    pub create_safety_backup: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BackupsCreateResult {
    pub created: bool,
    pub backup: Option<BackupEntry>,
    pub message: String,
}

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
pub struct CodeProjectSummary {
    pub id: String,
    pub name: String,
    pub path: String,
    pub branch: String,
    pub dirty_count: usize,
    pub worktree_count: usize,
    pub open_threads: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ProjectsListResult {
    pub projects: Vec<CodeProjectSummary>,
}

// ---- Phase 9 M3 & M4: Flashcards, Habits, Canvas, Conflicts, Replace, Attachments, Lock & Notifications ----

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardDeckSummary {
    pub id: String,
    pub name: String,
    pub depth: usize,
    pub total_count: usize,
    pub due_count: usize,
    pub new_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardItem {
    pub id: String,
    pub deck: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub decks: Vec<String>,
    pub front: String,
    pub back: String,
    pub page_id: String,
    pub interval_days: u32,
    pub reps: u32,
    #[serde(default)]
    pub interval_previews: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// A picture occlusion card's picture and masks (`docs/SYNTAX.md` §15 "Picture occlusion
    /// cards"); `None` for every other card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occlusion: Option<FlashcardOcclusion>,
}

/// One mask of a picture occlusion card: its group (a card each), its rectangle in hundredths of a
/// per cent of the picture's width and height (`0..=10000`), its label (the answer) and hint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardOcclusionMask {
    pub group: u32,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub hint: String,
}

/// The picture of a picture occlusion card: the picture's link as written, the 0-based line it is
/// on, the group this card asks, every mask of the picture and the caption above it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardOcclusion {
    pub image: String,
    pub image_line: usize,
    pub group: u32,
    pub masks: Vec<FlashcardOcclusionMask>,
    /// The paragraph's other lines (Markdown), shown above the picture.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub caption: String,
}

/// A picture alone on its line in a deck note, which masks can be drawn over (with the masks it
/// has).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardOcclusionImage {
    pub page_id: String,
    pub image: String,
    pub image_line: usize,
    pub masks: Vec<FlashcardOcclusionMask>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardsDueResult {
    pub due_count: usize,
    pub reviewed_today: usize,
    pub cards: Vec<FlashcardItem>,
    #[serde(default)]
    pub decks: Vec<FlashcardDeckSummary>,
    /// The pictures of the deck notes masks can be drawn over (the picture occlusion editor).
    #[serde(default)]
    pub occlusion_images: Vec<FlashcardOcclusionImage>,
}

/// `flashcards.saveOcclusion`: the masks of the picture on line `image_line` of a note, written
/// back into its Markdown (`image` must still be the picture there).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardsSaveOcclusionParams {
    pub page_id: String,
    pub image: String,
    pub image_line: usize,
    pub masks: Vec<FlashcardOcclusionMask>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardsSaveOcclusionResult {
    pub page_id: String,
    pub image_line: usize,
    /// The masks written.
    pub masks: usize,
    /// Whether the note changed.
    pub changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardReviewParams {
    pub card_id: String,
    pub rating: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardReviewResult {
    pub card_id: String,
    pub next_interval_days: u32,
    pub remaining: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardDayStats {
    pub date: String,
    pub again: usize,
    pub hard: usize,
    pub good: usize,
    pub easy: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardForecastDay {
    pub date: String,
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardsStatsResult {
    pub total_cards: usize,
    pub due_count: usize,
    pub new_count: usize,
    pub learning_count: usize,
    pub review_count: usize,
    pub reviewed_today: usize,
    pub retention_30d_pct: f64,
    pub total_reviews_30d: usize,
    pub streak_days: u32,
    pub daily_reviews: Vec<FlashcardDayStats>,
    pub forecast_7d: Vec<FlashcardForecastDay>,
    pub using_custom_weights: bool,
    pub logged_reviews: usize,
    pub min_reviews_for_fit: usize,
}

fn default_base_ease() -> i32 {
    250
}

fn default_easy_bonus() -> f64 {
    1.3
}

fn default_lapses_interval_change() -> f64 {
    0.5
}

fn default_max_note_interval() -> i32 {
    36525
}

fn default_new_per_day() -> i32 {
    20
}

fn default_desired_retention() -> i32 {
    90
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardsSettingsDto {
    #[serde(default = "default_new_per_day")]
    pub new_per_day: i32,
    #[serde(default = "default_desired_retention")]
    pub desired_retention: i32,
    pub tags: Vec<String>,
    pub single_line_separator: String,
    pub single_line_reversed_separator: String,
    pub multiline_separator: String,
    pub multiline_reversed_separator: String,
    #[serde(default)]
    pub multiline_end_marker: String,
    pub cloze_highlights: bool,
    pub cloze_bold: bool,
    pub cloze_curly: bool,
    pub folders_as_decks: bool,
    pub type_answer: bool,
    #[serde(default)]
    pub open_random_note: bool,
    #[serde(default)]
    pub review_tags: Vec<String>,
    #[serde(default)]
    pub tags_to_ignore: Vec<String>,
    #[serde(default)]
    pub note_tags_to_ignore: Vec<String>,
    #[serde(default)]
    pub folders_to_ignore: Vec<String>,
    #[serde(default)]
    pub cloze_patterns: Vec<String>,
    #[serde(default = "default_base_ease")]
    pub base_ease: i32,
    #[serde(default = "default_easy_bonus")]
    pub easy_bonus: f64,
    #[serde(default = "default_lapses_interval_change")]
    pub lapses_interval_change: f64,
    #[serde(default = "default_max_note_interval")]
    pub max_note_interval: i32,
    #[serde(default = "default_true")]
    pub load_balance: bool,
    pub using_custom_weights: bool,
    pub fsrs_weights: Vec<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardsSaveSettingsParams {
    #[serde(default)]
    pub new_per_day: Option<i32>,
    #[serde(default)]
    pub desired_retention: Option<i32>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    #[serde(default)]
    pub single_line_separator: Option<String>,
    #[serde(default)]
    pub single_line_reversed_separator: Option<String>,
    #[serde(default)]
    pub multiline_separator: Option<String>,
    #[serde(default)]
    pub multiline_reversed_separator: Option<String>,
    #[serde(default)]
    pub multiline_end_marker: Option<String>,
    #[serde(default)]
    pub cloze_highlights: Option<bool>,
    #[serde(default)]
    pub cloze_bold: Option<bool>,
    #[serde(default)]
    pub cloze_curly: Option<bool>,
    #[serde(default)]
    pub folders_as_decks: Option<bool>,
    #[serde(default)]
    pub type_answer: Option<bool>,
    #[serde(default)]
    pub open_random_note: Option<bool>,
    #[serde(default)]
    pub review_tags: Option<Vec<String>>,
    #[serde(default)]
    pub tags_to_ignore: Option<Vec<String>>,
    #[serde(default)]
    pub note_tags_to_ignore: Option<Vec<String>>,
    #[serde(default)]
    pub folders_to_ignore: Option<Vec<String>>,
    #[serde(default)]
    pub cloze_patterns: Option<Vec<String>>,
    #[serde(default)]
    pub base_ease: Option<i32>,
    #[serde(default)]
    pub easy_bonus: Option<f64>,
    #[serde(default)]
    pub lapses_interval_change: Option<f64>,
    #[serde(default)]
    pub max_note_interval: Option<i32>,
    #[serde(default)]
    pub load_balance: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardsFitParams {
    #[serde(default)]
    pub from_defaults: bool,
    #[serde(default)]
    pub reset_to_defaults: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardsFitResult {
    pub fitted: bool,
    pub saved: bool,
    pub reset: bool,
    pub cards: usize,
    pub reviews: usize,
    pub needed: usize,
    pub loss_before: f64,
    pub loss_after: f64,
    pub improvement_pct: f64,
    pub weights: Vec<f64>,
    pub summary: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum HabitScheduleKind {
    #[default]
    Daily,
    EveryNDays,
    TimesPerWeek,
    Weekdays,
    MonthDay,
    TimesPerPeriod,
    Invalid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum HabitSchedulePeriod {
    Week,
    Month,
    Year,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum HabitStreakUnit {
    #[default]
    Days,
    Times,
    Weeks,
    Months,
    Years,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum HabitKind {
    #[default]
    Boolean,
    Numeric,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum HabitLogState {
    Done,
    Skipped,
    Clear,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HabitEntry {
    pub id: String,
    /// The name it is shown with: without the tags and links of its definition, unless they tell it
    /// apart from another habit. Calls go by `id`.
    pub name: String,
    pub target_per_week: u32,
    pub streak: u32,
    pub completed_today: bool,
    #[serde(rename = "last14Days")]
    pub last14_days: Vec<bool>,
    #[serde(default)]
    pub schedule_kind: HabitScheduleKind,
    #[serde(default)]
    pub weekdays: Vec<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_interval: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub month_day: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_period: Option<HabitSchedulePeriod>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_times: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_raw: Option<String>,
    #[serde(default)]
    pub kind: HabitKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_value: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub today_value: Option<f64>,
    #[serde(default)]
    pub best_streak: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub streak_unit: Option<HabitStreakUnit>,
    /// Legacy-named overall completion rate (0–100) since the habit's start (up to 3660 days);
    /// `0` when no due day or period lies in the window (see `completion_rate` for the nullable
    /// form).
    #[serde(default)]
    pub completion_rate_30d: u32,
    /// Overall completion rate (0–100) since the habit's start (up to 3660 days), or `None` when
    /// no due day or period lies in the window (or the schedule is invalid).
    #[serde(default)]
    pub completion_rate: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled_dates: Option<Vec<String>>,
    #[serde(default)]
    pub completed_dates: Vec<String>,
    #[serde(default)]
    pub skipped_dates: Vec<String>,
    #[serde(default)]
    pub values_by_date: BTreeMap<String, f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HabitsSummaryResult {
    pub today: String,
    pub habits: Vec<HabitEntry>,
    /// Why `.brulion/habits.json` could not be read, in the user's words; `habits` is empty then
    /// and every change is refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_problem: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HabitsToggleParams {
    pub habit_id: String,
    #[serde(default)]
    pub date: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HabitsToggleResult {
    pub habit: HabitEntry,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HabitsCreateParams {
    pub name: String,
    #[serde(default)]
    pub schedule_kind: HabitScheduleKind,
    #[serde(default)]
    pub target_per_week: Option<u32>,
    #[serde(default)]
    pub weekdays: Vec<u8>,
    #[serde(default)]
    pub kind: HabitKind,
    #[serde(default)]
    pub target_value: Option<f64>,
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub write_to_markdown: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HabitsUpdateParams {
    pub habit_id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub schedule_kind: Option<HabitScheduleKind>,
    #[serde(default)]
    pub target_per_week: Option<u32>,
    #[serde(default)]
    pub weekdays: Option<Vec<u8>>,
    #[serde(default)]
    pub kind: Option<HabitKind>,
    #[serde(default)]
    pub target_value: Option<f64>,
    #[serde(default)]
    pub unit: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HabitsDeleteParams {
    pub habit_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HabitsDeleteResult {
    pub deleted: bool,
    pub habit_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HabitsLogParams {
    pub habit_id: String,
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub state: Option<HabitLogState>,
    #[serde(default)]
    pub value: Option<f64>,
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum ConflictResolutionChoice {
    Local,
    Remote,
    Both,
    Merged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum ConflictHunkKind {
    Ok,
    Conflict,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ConflictHunkDto {
    pub kind: ConflictHunkKind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub base: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remote: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ConflictEntry {
    pub id: String,
    pub path: String,
    pub local_updated_at: String,
    pub remote_updated_at: String,
    pub local_preview: String,
    pub remote_preview: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_preview: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub local_content: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub remote_content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_content: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hunks: Vec<ConflictHunkDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ConflictsListResult {
    pub conflicts: Vec<ConflictEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ConflictsResolveParams {
    pub conflict_id: String,
    pub choice: ConflictResolutionChoice,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged_content: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ConflictsResolveResult {
    pub resolved: bool,
    pub remaining: usize,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum AttachmentKind {
    Image,
    Pdf,
    Audio,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum AttachmentFilterKind {
    #[default]
    All,
    Image,
    Pdf,
    Audio,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AttachmentReference {
    pub page_id: String,
    pub page_title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AttachmentItem {
    pub id: String,
    pub path: String,
    pub name: String,
    pub kind: AttachmentKind,
    pub size_bytes: u64,
    pub updated_at: String,
    pub referenced_by: Vec<AttachmentReference>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ocr_snippet: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AttachmentsListParams {
    #[serde(default)]
    pub kind: Option<AttachmentFilterKind>,
    #[serde(default)]
    pub query: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AttachmentsListResult {
    pub items: Vec<AttachmentItem>,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct LockStatus {
    pub enabled: bool,
    pub locked: bool,
    pub encrypted_vault: bool,
    pub auto_lock_minutes: u32,
    #[serde(default)]
    pub configured: bool,
    #[serde(default)]
    pub pin_configured: bool,
    #[serde(default)]
    pub idle_timeout_minutes: u32,
    #[serde(default)]
    pub lock_on_background: bool,
    #[serde(default)]
    pub retry_after_ms: i64,
    #[serde(default)]
    pub failed_attempts: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(default)]
    pub keyring_count: usize,
    /// Whether an encrypted note or passage, or a password of one, is open in this session. When
    /// none is, a window shows no text of any.
    #[serde(default)]
    pub encrypted_notes_open: bool,
    /// When to send the next `lock.activity` `tick`: then the encrypted notes lock if nothing uses
    /// them until then, or the keys kept for the last saves into locked ones go. Absent when there
    /// is nothing to wait for (none is open, or they stay open until the notebook is locked).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encrypted_notes_check_in_ms: Option<i64>,
    /// Why the notebook is open without a PIN although it may have one, in the user's words: this
    /// device's `applock.json` is there and cannot be read. Gone with a new PIN, or once the file
    /// can be read; until then only `lock.configure` with a new PIN writes over it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_problem: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct LockUnlockParams {
    #[serde(default)]
    pub passphrase: String,
    /// Set to `true` only after OS biometric / screen-lock authentication (`BiometricPrompt`)
    /// succeeded and `settings.biometric_unlock` is enabled.
    #[serde(default)]
    pub biometric_verified: bool,
}

impl fmt::Debug for LockUnlockParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LockUnlockParams")
            .field("passphrase", &"[REDACTED]")
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct LockUnlockResult {
    pub unlocked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default)]
    pub retry_after_ms: i64,
    #[serde(default)]
    pub failed_attempts: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct LockLockResult {
    pub locked: bool,
}

// ---- Wave 8: Cryptographic App Lock & Real Encrypted Notes (.mdenc + Inline Meld Encrypt) -------

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct LockConfigureParams {
    #[serde(default)]
    pub current_passphrase: Option<String>,
    #[serde(default)]
    pub new_passphrase: Option<String>,
    #[serde(default)]
    pub remove_pin: Option<bool>,
    #[serde(default)]
    pub idle_timeout_minutes: Option<u32>,
    #[serde(default)]
    pub lock_on_background: Option<bool>,
    #[serde(default)]
    pub hint: Option<String>,
}

impl fmt::Debug for LockConfigureParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LockConfigureParams")
            .field(
                "current_passphrase",
                &self.current_passphrase.as_ref().map(|_| "[REDACTED]"),
            )
            .field(
                "new_passphrase",
                &self.new_passphrase.as_ref().map(|_| "[REDACTED]"),
            )
            .field("remove_pin", &self.remove_pin)
            .field("idle_timeout_minutes", &self.idle_timeout_minutes)
            .field("lock_on_background", &self.lock_on_background)
            .field("hint", &self.hint)
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum LockActivityEvent {
    Activity,
    Background,
    Foreground,
    Tick,
    /// Only about the encrypted notes ([`LockActivityParams::encrypted_notes_idle_ms`], and
    /// whether their time is over): App Lock's own time neither starts again nor is looked at.
    EncryptedNotes,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct LockActivityParams {
    pub event: LockActivityEvent,
    /// How long ago the user last typed or moved in a page that shows an encrypted note or
    /// passage. It counts as a use of the encrypted notes; reading a page does not, as the app
    /// reads it by itself too (a sync, another program's change).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encrypted_notes_idle_ms: Option<i64>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct InlineEncryptedSpanDto {
    pub index: usize,
    pub start: usize,
    pub end: usize,
    pub hint: String,
    pub version: String,
    pub hidden: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decrypted_text: Option<String>,
}

impl fmt::Debug for InlineEncryptedSpanDto {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InlineEncryptedSpanDto")
            .field("index", &self.index)
            .field("start", &self.start)
            .field("end", &self.end)
            .field("hint", &self.hint)
            .field("version", &self.version)
            .field("hidden", &self.hidden)
            .field(
                "decrypted_text",
                &self.decrypted_text.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EncryptionStatusResult {
    pub page_id: String,
    pub path: String,
    pub is_encrypted_note: bool,
    pub is_unlocked: bool,
    pub hint: String,
    pub inline_spans: Vec<InlineEncryptedSpanDto>,
    pub keyring_count: usize,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EncryptionUnlockNoteParams {
    pub page_id: String,
    pub password: String,
}

impl fmt::Debug for EncryptionUnlockNoteParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EncryptionUnlockNoteParams")
            .field("page_id", &self.page_id)
            .field("password", &"[REDACTED]")
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EncryptionUnlockNoteResult {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<PageDetail>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub keyring_count: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EncryptionLockNoteParams {
    #[serde(default)]
    pub page_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EncryptionLockNoteResult {
    pub ok: bool,
    pub keyring_count: usize,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EncryptionEncryptNoteParams {
    pub page_id: String,
    pub password: String,
    #[serde(default)]
    pub hint: Option<String>,
}

impl fmt::Debug for EncryptionEncryptNoteParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EncryptionEncryptNoteParams")
            .field("page_id", &self.page_id)
            .field("password", &"[REDACTED]")
            .field("hint", &self.hint)
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EncryptionDecryptNoteParams {
    pub page_id: String,
    pub password: String,
}

impl fmt::Debug for EncryptionDecryptNoteParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EncryptionDecryptNoteParams")
            .field("page_id", &self.page_id)
            .field("password", &"[REDACTED]")
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EncryptionNoteTransformResult {
    pub ok: bool,
    pub page_id: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<PageDetail>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EncryptionEncryptInlineParams {
    pub page_id: String,
    pub text: String,
    pub password: String,
    #[serde(default)]
    pub hint: Option<String>,
    #[serde(default)]
    pub hidden: Option<bool>,
    #[serde(default)]
    pub start: Option<usize>,
    #[serde(default)]
    pub end: Option<usize>,
}

impl fmt::Debug for EncryptionEncryptInlineParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EncryptionEncryptInlineParams")
            .field("page_id", &self.page_id)
            .field("text", &"[REDACTED]")
            .field("password", &"[REDACTED]")
            .field("hint", &self.hint)
            .field("hidden", &self.hidden)
            .field("start", &self.start)
            .field("end", &self.end)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EncryptionEncryptInlineResult {
    pub ok: bool,
    pub fragment: String,
    pub page: PageDetail,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EncryptionDecryptInlineParams {
    pub page_id: String,
    pub span_index: usize,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub permanent: Option<bool>,
}

impl fmt::Debug for EncryptionDecryptInlineParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EncryptionDecryptInlineParams")
            .field("page_id", &self.page_id)
            .field("span_index", &self.span_index)
            .field("password", &self.password.as_ref().map(|_| "[REDACTED]"))
            .field("permanent", &self.permanent)
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EncryptionDecryptInlineResult {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plaintext: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<PageDetail>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl fmt::Debug for EncryptionDecryptInlineResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EncryptionDecryptInlineResult")
            .field("ok", &self.ok)
            .field("plaintext", &self.plaintext.as_ref().map(|_| "[REDACTED]"))
            .field("page", &self.page.as_ref().map(|p| &p.id))
            .field("error", &self.error)
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum NotificationKind {
    Reminder,
    Sync,
    Agent,
    Backup,
    System,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct NotificationItem {
    pub id: String,
    pub kind: NotificationKind,
    pub title: String,
    pub body: String,
    pub timestamp: String,
    pub read: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<NavigateTarget>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct NotificationsListResult {
    pub unread_count: usize,
    pub items: Vec<NotificationItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct NotificationsMarkAllReadResult {
    pub unread_count: usize,
}

// ---- Wave 7A: Vault Lifecycle (Trash, History, Cleanup), Periodic, Templates, Stats & QR --------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TrashItemDto {
    pub trash_path: String,
    pub original_path: String,
    pub title: String,
    pub deleted_at: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TrashListResult {
    pub items: Vec<TrashItemDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TrashPathParams {
    pub trash_path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TrashRestoreResult {
    pub restored_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TrashDeleteResult {
    pub ok: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TrashEmptyResult {
    pub removed_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntryDto {
    pub id: String,
    pub timestamp_ms: i64,
    pub size_bytes: u64,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HistoryListResult {
    pub page_id: String,
    pub path: String,
    pub entries: Vec<HistoryEntryDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HistorySnapshotParams {
    pub page_id: String,
    pub snapshot_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum DiffLineKind {
    Context,
    Added,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DiffLineDto {
    pub kind: DiffLineKind,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_line: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_line: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HistoryReadResult {
    pub snapshot_id: String,
    pub content: String,
    pub current_content: String,
    pub diff_lines: Vec<DiffLineDto>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum CleanupItemKind {
    Attachment,
    OrphanPage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CleanupItemDto {
    pub path: String,
    pub title: String,
    pub kind: CleanupItemKind,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CleanupScanResult {
    pub items: Vec<CleanupItemDto>,
    pub total_bytes: u64,
    /// Files that can name others and could not be read: what they may name is not in `items`.
    pub unread: Vec<CleanupUnreadDto>,
    /// How many notes are encrypted, or have an encrypted passage, and are locked. Which ones is
    /// not told.
    pub locked_notes: usize,
    /// How many files are left out only because one of `unread` may name them.
    pub withheld: usize,
    /// Files of `items` may be used all the same: a note is locked, or a file is `names_unknown`.
    pub uncertain: bool,
}

/// Why the clean-up could not read a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum CleanupUnreadReason {
    /// It does not read as what it should be: conflict marks, a typing error.
    Damaged,
    /// A part of it is missing.
    CutShort,
    /// A canvas beyond the limits.
    TooLarge,
    /// Not saved as UTF-8.
    NotUtf8,
    /// It does not open; also a folder that cannot be listed.
    Unreadable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CleanupUnreadDto {
    /// "" is the notebook's own folder.
    pub path: String,
    pub reason: CleanupUnreadReason,
    /// It may name more than its text at hand does: files of `items` may be used there.
    pub names_unknown: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CleanupTrashParams {
    pub paths: Vec<String>,
    /// The user was told that the files may be used where Brulion cannot read
    /// (`CleanupScanResult.uncertain`) and wants them moved.
    #[serde(default)]
    pub even_if_uncertain: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CleanupTrashResult {
    pub trashed_count: usize,
    pub trashed_paths: Vec<String>,
    /// Files that were asked for and stay: something names them by now, or a file that may name
    /// them cannot be read.
    pub kept_paths: Vec<String>,
    /// Files that could not be moved.
    pub failed_paths: Vec<String>,
    /// Nothing was moved: files that are still offered may be used where something cannot be read by
    /// now, and `evenIfUncertain` was not said.
    pub needs_confirmation: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum PeriodicKind {
    Weekly,
    Monthly,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PeriodicListParams {
    #[serde(default)]
    pub period: Option<PeriodicKind>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PeriodicNoteSummary {
    pub period: PeriodicKind,
    pub date: String,
    pub label: String,
    pub path: String,
    pub exists: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PeriodicListResult {
    pub current_weekly: PeriodicNoteSummary,
    pub current_monthly: PeriodicNoteSummary,
    pub weekly: Vec<PeriodicNoteSummary>,
    pub monthly: Vec<PeriodicNoteSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PeriodicOpenParams {
    pub period: PeriodicKind,
    #[serde(default)]
    pub date: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PeriodicOpenResult {
    /// The period's page: its note's path, or for a period without a note the path its first
    /// change will write (`page.read` answers for it with what the note starts with).
    pub page_id: String,
    pub path: String,
    pub label: String,
    pub period: PeriodicKind,
    /// Always `false`: opening a period's note makes no file.
    pub created: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TemplateEntryDto {
    pub path: String,
    pub name: String,
    pub preview: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TemplatesListResult {
    pub templates: Vec<TemplateEntryDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TemplateCreatePageParams {
    pub template_path: String,
    pub title: String,
    #[serde(default)]
    pub folder: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TemplateCreatePageResult {
    pub page_id: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TemplateSaveFromPageParams {
    pub page_id: String,
    pub template_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TemplateSaveFromPageResult {
    pub template_path: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StatsSummaryParams {
    #[serde(default)]
    pub page_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageStatsDto {
    pub page_id: String,
    pub title: String,
    pub words: usize,
    pub characters: usize,
    pub characters_no_spaces: usize,
    pub reading_minutes: usize,
    pub lines: usize,
    pub open_tasks: usize,
    pub done_tasks: usize,
    pub outgoing_links: usize,
    pub backlinks: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VaultStatsDto {
    pub total_pages: usize,
    pub total_journal_days: usize,
    pub total_words: usize,
    pub total_chars: usize,
    pub total_chars_no_spaces: usize,
    pub total_reading_minutes: usize,
    pub total_tasks_open: usize,
    pub total_tasks_done: usize,
    pub total_tags: usize,
    pub total_attachments: usize,
    pub current_journal_streak_days: usize,
    pub longest_journal_streak_days: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StatsSummaryResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<PageStatsDto>,
    pub vault: VaultStatsDto,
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

// ---- Wave 9: Natural-Language Dates, Vim Mode, Comments, Theme Pages & Interactive SVG Drawings -

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DatesParseParams {
    pub phrase: String,
    #[serde(default)]
    pub locale: Option<UiLanguage>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct DatesParseResult {
    pub matched: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iso_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    pub label: String,
    pub markdown_token: String,
    pub reminder_token: String,
    pub alarm_token: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VimFeedParams {
    pub text: String,
    pub line: usize,
    pub column: usize,
    #[serde(default)]
    pub mode: Option<String>,
    pub key: String,
    #[serde(default)]
    pub ctrl: Option<bool>,
    #[serde(default)]
    pub alt: Option<bool>,
    #[serde(default)]
    pub shift: Option<bool>,
    /// The page the text is of. The engine forgets what it holds when encrypted notes lock, if a
    /// key was pressed in one; without a page the text counts as one of theirs.
    #[serde(default)]
    pub page_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VimPositionDto {
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VimFeedResult {
    pub text: String,
    pub line: usize,
    pub column: usize,
    pub mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection_start: Option<VimPositionDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection_end: Option<VimPositionDto>,
    pub status_text: String,
    pub command_buffer: String,
    pub handled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VimResetParams {
    #[serde(default)]
    pub mode: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VimResetResult {
    pub mode: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CommentItemDto {
    pub id: String,
    pub page_id: String,
    /// The `^id` (without the caret) of the block the comment is about; left out for a comment
    /// on the page itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_id: Option<String>,
    pub author: String,
    pub body: String,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
    pub resolved: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CommentThreadDto {
    pub root: CommentItemDto,
    pub replies: Vec<CommentItemDto>,
    pub resolved: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CommentListResult {
    pub page_id: String,
    pub open_count: usize,
    pub threads: Vec<CommentThreadDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CommentsAddParams {
    pub page_id: String,
    pub body: String,
    /// The `^id` of the block the comment is about (with or without the caret; the block has it
    /// in the note already — `editor.command` `ensureBlockId` gives it one). Left out or blank:
    /// a comment on the page itself. Anything that is no block id (`[A-Za-z0-9-]+`) is refused.
    #[serde(default)]
    pub block_id: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub quote: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CommentsResolveParams {
    pub page_id: String,
    pub comment_id: String,
    pub resolved: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CommentsDeleteParams {
    pub page_id: String,
    pub comment_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ThemePageDto {
    pub path: String,
    pub page_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub token_count: usize,
    pub issues: Vec<String>,
    pub css_variables: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ThemesListResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_theme_path: Option<String>,
    pub pages: Vec<ThemePageDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ThemesApplyParams {
    #[serde(default)]
    pub theme_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ThemesApplyResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_theme_path: Option<String>,
    pub applied_tokens: usize,
    pub css_variables: BTreeMap<String, String>,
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

// ---- Wave 10: Full Obsidian Parity (Canvas 1.0, Bases, Properties, Bookmarks, Composer, Snippets, Hotkeys, Workspaces) ----

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageFootnoteDto {
    pub id: String,
    pub index: usize,
    pub text: String,
    pub inline: bool,
    pub ref_line: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub def_line: Option<usize>,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VaultPropertySummaryDto {
    pub key: String,
    pub value_type: String,
    pub count: usize,
    pub page_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PropertiesListResult {
    pub properties: Vec<VaultPropertySummaryDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PropertiesManageParams {
    pub action: String,
    pub key: String,
    #[serde(default)]
    pub new_key: Option<String>,
    #[serde(default)]
    pub value_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PropertiesManageResult {
    pub ok: bool,
    pub modified_pages: usize,
    pub properties: Vec<VaultPropertySummaryDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BookmarkItemDto {
    pub id: String,
    pub kind: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subpath: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<BookmarkItemDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BookmarksListResult {
    pub items: Vec<BookmarkItemDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BookmarksSaveParams {
    pub items: Vec<BookmarkItemDto>,
    /// Snapshot of the bookmark list the caller last read. When provided, `bookmarks.save`
    /// performs a 3-way merge against the live `.brulion/bookmarks.json` so externally added
    /// bookmarks are preserved instead of overwritten.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_items: Option<Vec<BookmarkItemDto>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageMergeParams {
    pub source_page_id: String,
    pub target_page_id: String,
    #[serde(default)]
    pub delete_source: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageMergeResult {
    pub target_page: PageDetail,
    pub updated_links: usize,
    pub deleted_source: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageExtractParams {
    pub source_page_id: String,
    pub title: String,
    pub selection: String,
    #[serde(default)]
    pub embed: Option<bool>,
    #[serde(default)]
    pub folder_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageExtractResult {
    pub source_page: PageDetail,
    pub created_page: PageDetail,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageCreateUniqueParams {
    #[serde(default)]
    pub title_suffix: Option<String>,
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub template_path: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageRandomParams {
    #[serde(default)]
    pub exclude_page_id: Option<String>,
    #[serde(default)]
    pub folder_id: Option<String>,
    #[serde(default)]
    pub tag: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageRandomResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageLinkMentionParams {
    pub source_page_id: String,
    pub target_page_id: String,
    #[serde(default)]
    pub snippet: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageLinkMentionResult {
    pub linked: bool,
    pub source_page_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageSaveAttachmentParams {
    pub filename: String,
    pub base64_data: String,
    #[serde(default)]
    pub page_id: Option<String>,
    /// The page the caller adds the link to itself (`page.append`): when it can take none, the
    /// answer is its refusal and nothing is saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub for_page_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageSaveAttachmentResult {
    pub path: String,
    pub embed_markdown: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TemplatesInsertParams {
    pub template_path: String,
    #[serde(default)]
    pub page_id: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TemplatesInsertResult {
    pub expanded: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor_offset: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CssSnippetDto {
    pub name: String,
    pub enabled: bool,
    pub css: String,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SnippetsListResult {
    pub snippets: Vec<CssSnippetDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SnippetsSaveParams {
    pub name: String,
    pub css: String,
    #[serde(default)]
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SnippetsToggleParams {
    pub name: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SnippetsDeleteParams {
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HotkeyBindingDto {
    pub command_id: String,
    pub keys: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HotkeysListResult {
    pub bindings: Vec<HotkeyBindingDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HotkeysSetParams {
    pub command_id: String,
    #[serde(default)]
    pub keys: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceLayoutDto {
    pub name: String,
    pub state_json: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WorkspacesListResult {
    pub workspaces: Vec<WorkspaceLayoutDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WorkspacesSaveParams {
    pub name: String,
    #[serde(default)]
    pub state_json: Option<String>,
    #[serde(default)]
    pub delete: Option<bool>,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TabsPinParams {
    pub tab_id: String,
    pub pinned: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BackupsRestoreParams {
    pub backup_name: String,
    #[serde(default)]
    pub dry_run: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BackupsRestoreResult {
    pub ok: bool,
    pub dry_run: bool,
    pub restored_files: usize,
    pub trashed_files: usize,
    #[serde(default)]
    pub added_files: usize,
    #[serde(default)]
    pub overwritten_files: usize,
    #[serde(default)]
    pub foreign_vault: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub safety_backup_name: Option<String>,
    pub message: String,
}

// ---- Gym (Workout Log, Plans, Progress, Volume, Body Weight & Catalog) --------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum GymUnit {
    #[default]
    Kg,
    Lb,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymSetDto {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reps: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rpe: Option<f64>,
    #[serde(default)]
    pub bodyweight: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_sec: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance_km: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymExerciseEntryDto {
    pub id: String,
    pub name: String,
    pub page_id: String,
    pub line: usize,
    pub done: bool,
    /// Whether the line names it with a `[[link]]` (kept in the shell, not sent).
    #[serde(skip)]
    pub linked: bool,
    pub raw_summary: String,
    pub sets: Vec<GymSetDto>,
    pub volume: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub est_1rm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_weight: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_reps: Option<u32>,
    #[serde(default)]
    pub muscles: Vec<String>,
    /// The bundled catalog exercise this one is (by name or alias), when it is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_id: Option<String>,
    /// The catalog's free-exercise-db frames (start, end) as `https://` addresses.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<String>,
    /// Photos, videos and links of the exercise's note (`video::` / `media::`, embeds).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media: Vec<GymMediaDto>,
}

/// What a Gym exercise's media item is: a photo, a video, or an `https://` link opened in the
/// browser (a video site's page).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum GymMediaKind {
    Image,
    Video,
    Link,
}

/// A photo, video or link of an exercise note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymMediaDto {
    pub kind: GymMediaKind,
    /// A notebook-relative attachment path (`remote == false`) or an `https://` address.
    pub src: String,
    pub remote: bool,
    /// A notebook file the note names that the notebook does not have.
    pub missing: bool,
    /// The file's name, or the address's host.
    pub label: String,
}

/// An exercise note with media: its title, aliases and the catalog exercise it names, so the
/// view finds it for any exercise of that name (`gym.summary`'s `exerciseMedia`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymExerciseMediaDto {
    pub name: String,
    pub page_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    pub media: Vec<GymMediaDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymWorkoutDto {
    pub date: String,
    pub page_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_name: Option<String>,
    pub rest_seconds: u32,
    pub exercises: Vec<GymExerciseEntryDto>,
    pub total_sets: usize,
    pub total_volume: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymPlanExerciseDto {
    pub name: String,
    pub target_sets: u32,
    pub target_reps: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_weight: Option<f64>,
    pub progression_step: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_duration_sec: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_distance_km: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sets: Vec<GymSetDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sets_summary: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymPlanDto {
    pub page_id: String,
    pub title: String,
    pub rest_seconds: u32,
    pub exercises: Vec<GymPlanExerciseDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymProgressPointDto {
    pub date: String,
    pub top_weight: f64,
    pub est_1rm: f64,
    pub volume: f64,
    pub sets: usize,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymExerciseProgressDto {
    pub name: String,
    pub pr_weight: f64,
    pub pr_1rm: f64,
    pub sessions: usize,
    pub last_date: String,
    pub history: Vec<GymProgressPointDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymMuscleWeekDto {
    pub week_label: String,
    pub sets: f64,
    pub volume: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymVolumeRowDto {
    pub muscle: String,
    pub this_week_sets: f64,
    pub this_week_volume: f64,
    pub avg_weekly_sets: f64,
    pub avg_weekly_volume: f64,
    pub weeks: Vec<GymMuscleWeekDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymWeighInDto {
    pub date: String,
    pub weight: f64,
    pub trend: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_fat_pct: Option<f64>,
    #[serde(default)]
    pub note: String,
    pub page_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymCatalogExerciseDto {
    pub id: String,
    pub name: String,
    pub primary_muscles: Vec<String>,
    pub secondary_muscles: Vec<String>,
    pub equipment: String,
    pub category: String,
    pub level: String,
    pub instructions: Vec<String>,
    /// The catalog's free-exercise-db frames (start, end) as `https://` addresses.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<String>,
    /// Photos, videos and links of the exercise's note.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media: Vec<GymMediaDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymSummaryParams {
    #[serde(default)]
    pub unit: Option<GymUnit>,
    #[serde(default)]
    pub weeks: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymSummaryResult {
    pub today: String,
    pub unit: GymUnit,
    /// The gym's rest time between sets (the extension's `rest` setting): what a workout or a
    /// plan without a `rest::` of its own rests.
    pub rest_seconds: u32,
    pub today_workouts: Vec<GymWorkoutDto>,
    pub recent_workouts: Vec<GymWorkoutDto>,
    pub plans: Vec<GymPlanDto>,
    pub progress: Vec<GymExerciseProgressDto>,
    pub volume: Vec<GymVolumeRowDto>,
    pub weigh_ins: Vec<GymWeighInDto>,
    pub catalog: Vec<GymCatalogExerciseDto>,
    /// Every exercise note with media, for exercises of the full catalog the view loads itself.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exercise_media: Vec<GymExerciseMediaDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymLogSetParams {
    pub exercise: String,
    #[serde(default)]
    pub weight: Option<f64>,
    #[serde(default)]
    pub reps: Option<u32>,
    #[serde(default)]
    pub sets_count: Option<u32>,
    #[serde(default)]
    pub rpe: Option<f64>,
    #[serde(default)]
    pub bodyweight: bool,
    #[serde(default)]
    pub duration_sec: Option<u32>,
    #[serde(default)]
    pub distance_km: Option<f64>,
    #[serde(default)]
    pub unit: Option<GymUnit>,
    #[serde(default)]
    pub done: Option<bool>,
    #[serde(default)]
    pub workout_title: Option<String>,
    #[serde(default)]
    pub date: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymStartPlanParams {
    pub plan_page_id: String,
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub unit: Option<GymUnit>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymToggleExerciseParams {
    pub page_id: String,
    pub line: usize,
    #[serde(default)]
    pub done: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymLogWeightParams {
    pub weight: f64,
    #[serde(default)]
    pub unit: Option<GymUnit>,
    #[serde(default)]
    pub body_fat_pct: Option<f64>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub date: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymMutationResult {
    pub ok: bool,
    pub page_id: String,
    pub summary: GymSummaryResult,
    /// `gym.logSet`: the rest between sets, in seconds, of the workout the set went into; none
    /// when it is not one of today's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rest_seconds: Option<u32>,
}

/// `gym.exercises`: a search of the full bundled exercise catalog (`exercises.json`, 879
/// exercises, with their instructions and free-exercise-db frames). Needs no open notebook.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymExercisesParams {
    /// Words every one of which an exercise's id, Polish or English name, alias, muscles,
    /// equipment or category contains (any case, any diacritics); exact and prefix name matches
    /// first.
    #[serde(default)]
    pub query: Option<String>,
    /// Primary muscle groups, any of which an exercise works (an id such as `chest`, or a Polish
    /// or English label or synonym such as `klatka piersiowa`).
    #[serde(default)]
    pub muscles: Vec<String>,
    /// One muscle group an exercise works as a primary or a secondary muscle.
    #[serde(default)]
    pub muscle_group: Option<String>,
    /// Equipment ids (`barbell`, `kettlebell`, `body-only`), any of which an exercise uses.
    #[serde(default)]
    pub equipment: Vec<String>,
    /// `pl`, `en` or `de` (German labels fall back to English); the shell's language when absent.
    #[serde(default)]
    pub locale: Option<String>,
    /// At most this many items (1–1000, default 40); `total` counts them all.
    #[serde(default)]
    pub limit: Option<usize>,
}

/// One value of a catalog filter (a muscle group, a piece of equipment): its id, its label in the
/// result's language and how many exercises have it (as a primary muscle).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymExerciseFacetDto {
    pub id: String,
    pub label: String,
    pub count: usize,
}

/// One exercise of the bundled catalog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymExerciseItemDto {
    pub id: String,
    /// The name in the result's language.
    pub name: String,
    pub name_pl: String,
    pub name_en: String,
    pub aliases: Vec<String>,
    pub primary_muscles: Vec<String>,
    pub primary_muscle_labels: Vec<String>,
    pub secondary_muscles: Vec<String>,
    pub secondary_muscle_labels: Vec<String>,
    pub equipment: String,
    pub equipment_label: String,
    pub category: String,
    pub category_label: String,
    pub level: String,
    pub level_label: String,
    /// The steps in the result's language (Polish, else English).
    pub instructions: Vec<String>,
    /// The free-exercise-db frames (start, end) as `https://` addresses.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymExercisesResult {
    /// How many exercises match (all of them, not only the items returned).
    pub total: usize,
    /// The language of names, labels and instructions: `pl`, `en` or `de`.
    pub locale: String,
    /// Every muscle group of the catalog, by label.
    pub muscles: Vec<GymExerciseFacetDto>,
    /// Every piece of equipment of the catalog, by label.
    #[serde(default)]
    pub equipment: Vec<GymExerciseFacetDto>,
    pub items: Vec<GymExerciseItemDto>,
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

// ---- Milestone 6A: Spellcheck, Writing Assistant, Block Refs, Headings & Input Rules -----------

/// One misspelled word of a `spell.check` text: its UTF-16 range and the word as written. Its
/// corrections are not part of the mark (computing them costs far more than the check): the
/// editor asks `spell.suggest` for the one word whose popover opens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SpellMarkDto {
    pub from: usize,
    pub to: usize,
    pub word: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SpellCheckParams {
    pub text: String,
    #[serde(default)]
    pub languages: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SpellCheckResult {
    pub enabled: bool,
    pub languages: Vec<String>,
    pub marks: Vec<SpellMarkDto>,
    pub dictionary_words: Vec<String>,
}

/// `spell.checkBatch`: checks multiple block texts in one RPC call, sharing the compiled
/// dictionaries, cached notebook vocabulary, and per-word lookup verdicts across all items.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SpellCheckBatchParams {
    pub texts: Vec<String>,
    #[serde(default)]
    pub languages: Option<Vec<String>>,
}

/// Batched spelling marks corresponding 1:1 with `SpellCheckBatchParams.texts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SpellCheckBatchResult {
    pub enabled: bool,
    pub languages: Vec<String>,
    pub results: Vec<Vec<SpellMarkDto>>,
    pub dictionary_words: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SpellWordParams {
    pub word: String,
}

/// `spell.suggest`: corrections of one word, in the languages of the request (the spelling
/// languages when `languages` is left out), as `spell.check` would check it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SpellSuggestParams {
    pub word: String,
    #[serde(default)]
    pub languages: Option<Vec<String>>,
}

/// Up to five corrections of `word`, the best first; empty when no dictionary of the languages
/// has one (or spell checking is off).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SpellSuggestResult {
    /// The word as the request gave it (trimmed), so an answer can be matched to its question.
    pub word: String,
    pub suggestions: Vec<String>,
}

/// Availability of a real Hunspell dictionary for one spelling language.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SpellDictionaryStatusDto {
    /// Primary language subtag (`"en"`, `"pl"`, `"de"`, …).
    pub language: String,
    /// True when a real Hunspell `.aff`/`.dic` dictionary is available for `language`.
    pub available: bool,
    /// Matched dictionary identifier (e.g. `"pl_PL"`, `"en_US"`), when `available` is true.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dictionary_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SpellConfigResult {
    pub enabled: bool,
    pub languages: Vec<String>,
    pub dictionary_words: Vec<String>,
    /// True when at least one real Hunspell dictionary is available on this host.
    #[serde(default)]
    pub available: bool,
    /// Per-language real dictionary availability so the UI can explain missing dictionaries.
    #[serde(default)]
    pub dictionaries: Vec<SpellDictionaryStatusDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SpellSetConfigParams {
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub languages: Option<Vec<String>>,
    #[serde(default)]
    pub dictionary_words: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WritingPresetDto {
    pub id: String,
    pub instruction: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WritingPresetsResult {
    pub presets: Vec<WritingPresetDto>,
    pub max_text: usize,
    pub max_context: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WritingDiffChangeDto {
    /// `"same"` | `"removed"` | `"added"`
    pub kind: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WritingDiffParams {
    pub before: String,
    pub after: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WritingDiffResult {
    pub changes: Vec<WritingDiffChangeDto>,
}

/// The editor's writing assistant asked for a run: what `ai_writing_run` of the desktop app takes.
/// `writing.request` builds what the model is told from it; `writing.finish` cleans the model's
/// `answer` for the note and diffs it against `text`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WritingRunParams {
    /// `"rewrite"` | `"continue"` | `"summarize"`
    #[serde(default)]
    pub action: String,
    /// A preset of `writing.presets`, or `"translate"` with `targetLanguage`.
    #[serde(default)]
    pub preset: String,
    #[serde(default)]
    pub target_language: String,
    /// The user's own words.
    #[serde(default)]
    pub instruction: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub before: String,
    #[serde(default)]
    pub after: String,
    #[serde(default)]
    pub page: String,
    #[serde(default)]
    pub inline: bool,
    /// `writing.finish` only: the model's answer.
    #[serde(default)]
    pub answer: String,
}

/// The request for the model that a [`WritingRunParams`] makes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WritingRequestResult {
    /// Why nothing can be sent ("" when it can): no text, a text too long, nothing to do. Then the
    /// other fields are empty: no prompt is built for a request that is not sent.
    pub problem: String,
    pub system: String,
    /// The one user message: the task, the user's own words, the note's text in its tags.
    pub message: String,
    /// The answer's token budget: at most 16000 (`brulion_writing::request`).
    pub max_tokens: u32,
    pub effort: String,
}

/// The model's answer as it goes into the note, and what it changes in the text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WritingFinishResult {
    /// Why the answer is not taken ("" when it is): the answer or the text is longer than
    /// `brulion_writing::MAX_ANSWER`.
    pub problem: String,
    pub result: String,
    /// What "Replace" writes in place of `text` (`brulion_writing::replacement`): the text and the
    /// continuation joined by the rules of the note, or the result with the text's own blanks.
    pub replacement: String,
    pub diff: Vec<WritingDiffChangeDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorBlocksParams {
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub page_id: Option<String>,
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorBlockRefDto {
    pub page_id: String,
    pub page_title: String,
    pub block_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explicit_id: Option<String>,
    pub text: String,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorBlocksResult {
    pub items: Vec<EditorBlockRefDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorHeadingsParams {
    #[serde(default)]
    pub page_title: Option<String>,
    #[serde(default)]
    pub query: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorHeadingRefDto {
    pub page_id: String,
    pub page_title: String,
    pub heading: String,
    pub level: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorHeadingsResult {
    pub items: Vec<EditorHeadingRefDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorInputRuleParams {
    pub text: String,
    pub cursor: usize,
    #[serde(default)]
    pub typed: Option<usize>,
    #[serde(default)]
    pub source_mode: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorInputRuleResult {
    pub matched: bool,
    pub from: usize,
    pub to: usize,
    pub replace: String,
}

/// `editor.pasteHtml`: HTML from the clipboard (`text/html`) and its `text/plain`, to Markdown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorPasteHtmlParams {
    pub html: String,
    /// The clipboard's `text/plain` (empty when it had none).
    #[serde(default)]
    pub text: String,
}

/// What `editor.pasteHtml` made of a paste.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum PasteHtmlOutcome {
    /// `markdown` holds the converted text.
    Converted,
    /// Brulion's own copy: its text is the Markdown it was made from.
    OwnCopy,
    /// The plain text already reads as Markdown (Obsidian, a code editor): it is what was meant.
    TextIsMarkdown,
    /// The HTML carries nothing the plain text lacks (a code editor's coloured spans).
    NoStructure,
    /// The HTML holds no text.
    Empty,
    /// Over `MAX_PASTE_HTML_BYTES`: not converted.
    TooLarge,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorPasteHtmlResult {
    pub outcome: PasteHtmlOutcome,
    /// The Markdown to paste (only with `converted`), without a trailing line break.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub markdown: Option<String>,
    /// Pictures left out: only absolute http(s) addresses stay.
    pub dropped_images: u32,
}

// ---- Reactive Shell Events ----------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum VaultChangeReason {
    Opened,
    /// Made in a folder that was not there, or was empty.
    Created,
    Closed,
    /// Its files are gone: what a window keeps for it goes, too.
    Deleted,
    /// Taken off the list alone: its files stay, and so does what a window keeps for it.
    Removed,
    Pages,
    Tasks,
    Journal,
    /// A board was saved by the view that shows it ([`CanvasSaveParams::from_view`]).
    Canvas,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum ToastTone {
    Neutral,
    Success,
    Warning,
    Danger,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "type")]
pub enum ShellEvent {
    #[serde(rename = "vault.changed", rename_all = "camelCase")]
    VaultChanged {
        vault_path: String,
        reason: VaultChangeReason,
    },
    #[serde(rename = "theme.changed", rename_all = "camelCase")]
    ThemeChanged {
        css_vars: BTreeMap<String, String>,
        dark: bool,
        new_look: bool,
        accent: AccentName,
        outline_style: OutlineStyle,
        reduce_motion: bool,
        #[serde(default)]
        theme_mode: ThemeMode,
        #[serde(default)]
        custom_accent: String,
        #[serde(default = "default_light_surface")]
        light_surface: String,
        #[serde(default = "default_dark_surface")]
        dark_surface: String,
        #[serde(default = "default_interface_scale")]
        interface_scale: i32,
        #[serde(default)]
        density: UiDensity,
        #[serde(default)]
        ui_font: String,
        #[serde(default)]
        reading_font: String,
        #[serde(default)]
        mono_font: String,
    },
    #[serde(rename = "settings.changed", rename_all = "camelCase")]
    SettingsChanged { settings: Box<AppSettingsSnapshot> },
    #[serde(rename = "extensions.changed", rename_all = "camelCase")]
    ExtensionsChanged { revision: u64 },
    /// Encrypted notes were locked: by the user (`page_id`: this one alone), with the app or the
    /// notebook, or as they were not used for the time set (`time_over`). A window shows none of
    /// their text. After the time was over, what was typed is taken for a few seconds more, and
    /// the window keeps what cannot be saved until the note is unlocked; a lock by hand drops it.
    /// `by_hand`: the user locked these notes themselves, not the app or the notebook.
    #[serde(rename = "encryption.locked", rename_all = "camelCase")]
    EncryptionLocked {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        page_id: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        time_over: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        by_hand: bool,
    },
    /// The encrypted note `page_id` was decrypted for good, with its password, and is gone: what a
    /// window hid until its unlock is there again.
    #[serde(rename = "encryption.decrypted", rename_all = "camelCase")]
    EncryptionDecrypted { page_id: String },
    /// The app was locked or unlocked, in whichever window: each shows the lock, or opens with it.
    #[serde(rename = "lock.changed", rename_all = "camelCase")]
    LockChanged { locked: bool },
    #[serde(rename = "sync.status", rename_all = "camelCase")]
    SyncStatus { status: SyncStatus },
    #[serde(rename = "reminder.upcoming", rename_all = "camelCase")]
    ReminderUpcoming { reminder: UpcomingReminder },
    #[serde(rename = "agent.status", rename_all = "camelCase")]
    AgentStatus {
        thread_id: String,
        state: AgentThreadState,
        waiting_count: usize,
        running_count: usize,
    },
    #[serde(rename = "navigate", rename_all = "camelCase")]
    Navigate { target: NavigateTarget },
    #[serde(rename = "toast", rename_all = "camelCase")]
    Toast {
        id: String,
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<ToastTone>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_command_id: Option<String>,
    },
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JournalCaptureParams {
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JournalDayContextParams {
    #[serde(default)]
    pub date: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JournalYearAgoItem {
    pub page_id: String,
    pub title: String,
    pub date: String,
    pub years_ago: i32,
    pub excerpt: String,
    pub block_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JournalDayPlanItem {
    pub id: String,
    pub time: String,
    pub title: String,
    /// `"event"` | `"reminder"` | `"task"`
    pub kind: String,
    pub page_id: String,
    pub page_title: String,
    pub done: bool,
    pub alarm: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JournalDayTaskItem {
    pub id: String,
    pub text: String,
    pub done: bool,
    pub overdue: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminder: Option<String>,
    pub page_id: String,
    pub page_title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JournalMissedReminderItem {
    pub id: String,
    pub text: String,
    pub when: String,
    pub alarm: bool,
    pub page_id: String,
    pub page_title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct JournalDayContextResult {
    pub date: String,
    pub year_ago: Vec<JournalYearAgoItem>,
    pub day_plan: Vec<JournalDayPlanItem>,
    pub day_tasks: Vec<JournalDayTaskItem>,
    pub missed_reminders: Vec<JournalMissedReminderItem>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PagesListMetaParams {
    #[serde(default)]
    pub query: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageMetaEntry {
    pub id: String,
    pub title: String,
    pub folder_id: String,
    pub folder_name: String,
    pub updated_at: String,
    pub updated_ms: i64,
    pub word_count: usize,
    pub backlink_count: usize,
    pub outgoing_link_count: usize,
    pub is_orphan: bool,
    pub encrypted: bool,
    pub favorite: bool,
    pub tags: Vec<String>,
    pub open_tasks: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PagesListMetaResult {
    pub pages: Vec<PageMetaEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum PagesBulkActionKind {
    AddTag,
    Favorite,
    Unfavorite,
    Delete,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PagesBulkActionParams {
    pub action: PagesBulkActionKind,
    pub page_ids: Vec<String>,
    #[serde(default)]
    pub tag: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PagesBulkActionResult {
    pub affected: usize,
    /// The notes that `delete` moved to the trash, as the caller named them: neither one that could
    /// not be deleted nor one that was not there.
    pub deleted_page_ids: Vec<String>,
    pub message: String,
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

// ---------------------------------------------------------------------------
// Milestone 7: Vault Structure Config, UI Layout DSL, Extension Source, Media Models
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VaultConfigDto {
    pub journals_folder: String,
    pub journal_file_format: String,
    pub journal_template: String,
    pub weekly_folder: String,
    pub weekly_file_format: String,
    pub weekly_template: String,
    pub monthly_folder: String,
    pub monthly_file_format: String,
    pub monthly_template: String,
    pub templates_folder: String,
    pub attachments_folder: String,
    pub new_pages_folder: String,
    pub default_reminder_time: String,
    pub week_starts_on: u8,
    pub journal_mode: NoteMode,
    pub page_mode: NoteMode,
    #[serde(default)]
    pub save_obsidian_settings: bool,
    #[serde(default)]
    pub follows_outside_links: bool,
    #[serde(default)]
    pub skipped_outside_links: bool,
    #[serde(default)]
    pub adopted_from_obsidian: Vec<String>,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub journal_preview: String,
    #[serde(default)]
    pub weekly_preview: String,
    #[serde(default)]
    pub monthly_preview: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VaultConfigPatch {
    #[serde(default)]
    pub journals_folder: Option<String>,
    #[serde(default)]
    pub journal_file_format: Option<String>,
    #[serde(default)]
    pub journal_template: Option<String>,
    #[serde(default)]
    pub weekly_folder: Option<String>,
    #[serde(default)]
    pub weekly_file_format: Option<String>,
    #[serde(default)]
    pub weekly_template: Option<String>,
    #[serde(default)]
    pub monthly_folder: Option<String>,
    #[serde(default)]
    pub monthly_file_format: Option<String>,
    #[serde(default)]
    pub monthly_template: Option<String>,
    #[serde(default)]
    pub templates_folder: Option<String>,
    #[serde(default)]
    pub attachments_folder: Option<String>,
    #[serde(default)]
    pub new_pages_folder: Option<String>,
    #[serde(default)]
    pub default_reminder_time: Option<String>,
    #[serde(default)]
    pub week_starts_on: Option<u8>,
    #[serde(default)]
    pub journal_mode: Option<NoteMode>,
    #[serde(default)]
    pub page_mode: Option<NoteMode>,
    #[serde(default)]
    pub save_obsidian_settings: Option<bool>,
    #[serde(default)]
    pub follows_outside_links: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct LayoutItemDto {
    pub id: String,
    pub visible: bool,
    #[serde(default)]
    pub separator_after: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct UiLayoutSnapshot {
    pub sidebar_hidden: bool,
    pub sidebar_sections: Vec<LayoutItemDto>,
    pub rail_items: Vec<LayoutItemDto>,
    pub rail_expands: bool,
    pub bottom_nav_tabs: Vec<String>,
    pub more_hidden: Vec<String>,
    pub tab_bar: bool,
    pub layout_follows_notebook: bool,
    pub dsl_text: String,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub available_more_ids: Vec<String>,
    #[serde(default)]
    pub max_bottom_tabs: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct UiLayoutPatch {
    #[serde(default)]
    pub sidebar_hidden: Option<bool>,
    #[serde(default)]
    pub sidebar_sections: Option<Vec<LayoutItemDto>>,
    #[serde(default)]
    pub rail_items: Option<Vec<LayoutItemDto>>,
    #[serde(default)]
    pub rail_expands: Option<bool>,
    #[serde(default)]
    pub bottom_nav_tabs: Option<Vec<String>>,
    #[serde(default)]
    pub more_hidden: Option<Vec<String>>,
    #[serde(default)]
    pub tab_bar: Option<bool>,
    #[serde(default)]
    pub layout_follows_notebook: Option<bool>,
    #[serde(default)]
    pub dsl_text: Option<String>,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct MediaModelInfoDto {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub size_mb: u32,
    pub installed: bool,
    pub active: bool,
    pub languages: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct MediaModelsStatusResult {
    pub semantic_models: Vec<MediaModelInfoDto>,
    pub whisper_models: Vec<MediaModelInfoDto>,
    pub ocr_indexed_count: usize,
    pub semantic_indexed_count: usize,
    pub total_notes: usize,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct MediaModelActionParams {
    /// `"semantic"` | `"whisper"` | `"ocr"`
    pub kind: String,
    #[serde(default)]
    pub model_id: Option<String>,
    /// `"download"` | `"delete"` | `"reindex"`
    pub action: String,
}

// ---- Milestone 8: Android Home-Screen Widgets (`brulion-app-widgets`) ----------------------------

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WidgetsSnapshotParams {
    #[serde(default)]
    pub locked: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WidgetsSnapshotResult {
    /// Byte-exact v1 snapshot JSON consumed by Android `WidgetSnapshot.kt` / `WidgetStore.kt`.
    pub snapshot_json: String,
    pub version: i32,
    pub built_at: String,
    pub locked: bool,
    pub task_count: usize,
    pub overdue_count: i32,
    pub today_count: i32,
    pub calendar_day_count: usize,
    pub favorites_count: usize,
    pub recent_count: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WidgetsApplyInboxParams {
    /// JSON array of queued widget entries (`WidgetInbox.kt` / `QuickAddActivity` format).
    #[serde(default)]
    pub actions_json: String,
    /// Task keys (`path:line`, the line 0-based) of tasks to check off, without the tasks' text:
    /// whatever open task stands on the line is completed. `done_items` is what the app sends.
    #[serde(default)]
    pub done_keys: Vec<String>,
    /// Tasks checked off in `TasksWidget` (`DoneQueue.kt`).
    #[serde(default)]
    pub done_items: Vec<WidgetDoneItem>,
    /// Root path of the notebook the entries were queued for (the snapshot's `vault.id`). When
    /// another notebook is open, nothing is applied and the call fails.
    #[serde(default)]
    pub vault: Option<String>,
}

/// A task checked off in the Tasks widget: where the widget's snapshot had it, and its text — the
/// note may have changed since, so the task is found again by it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WidgetDoneItem {
    /// Names the entry in `applied_ids` and `failed_ids`.
    pub id: String,
    pub path: String,
    /// 0-based, as in the snapshot.
    pub line: usize,
    /// The task's text as the widget showed it; empty when unknown (then only `line` counts).
    #[serde(default)]
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WidgetsApplyInboxResult {
    pub applied: usize,
    pub failed: usize,
    pub done_toggled: usize,
    pub message: String,
    pub modified_paths: Vec<String>,
    /// Entries that are settled and can leave the device's queue: written to the notebook, or a
    /// task that was already closed.
    pub applied_ids: Vec<String>,
    /// Entries that were not applied; they stay queued.
    pub failed_ids: Vec<String>,
    /// Which encrypted pages some of the failed entries wait for, and what to do about it. (`message`
    /// says it only when nothing was applied.)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locked_message: Option<String>,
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
    pub id: String,
    /// Documented slots from `docs/EXTENSIONS.md`: `"sidebar" | "toolbar" | "statusbar" | "pageMenu" | "blockMenu" | "slash" | "tabMenu" | "folderMenu" | "bottomNav" | "keyboardToolbar" | "share"` (plus legacy `"mobileBar"` alias).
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
