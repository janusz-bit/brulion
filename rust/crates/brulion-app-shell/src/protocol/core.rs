//! Core RPC primitives, structured errors, shared enums, and navigation targets.

use std::fmt;

use serde::{Deserialize, Serialize};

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
