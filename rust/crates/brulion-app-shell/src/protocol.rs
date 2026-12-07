//! Typed JSON-RPC request/response payloads and `ShellEvent` notifications matching
//! `web/src/rpc/protocol.ts` byte-for-byte in JSON (`camelCase` fields, exact enum tags),
//! plus the Phase 9 Milestone 2 extensions.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

/// All 49 RPC method names supported by [`crate::AppShell`] (38 core methods from
/// `web/src/rpc/protocol.ts` + 11 Phase 9 M2 extensions).
pub const RPC_METHODS: &[&str] = &[
    "app.bootstrap",
    "theme.getCssVariables",
    "theme.setAppearance",
    "vault.open",
    "vault.create",
    "vault.close",
    "vault.status",
    "tree.list",
    "journal.list",
    "page.read",
    "page.write",
    "page.create",
    "page.rename",
    "page.delete",
    "page.backlinks",
    "page.outline",
    "page.toggleFavorite",
    "page.setProperty",
    "page.deleteProperty",
    "editor.open",
    "editor.command",
    "editor.blocks",
    "tasks.list",
    "tasks.toggle",
    "tasks.add",
    "calendar.range",
    "search.query",
    "tags.list",
    "graph.data",
    "commands.list",
    "commands.run",
    "tabs.state",
    "tabs.open",
    "tabs.close",
    "tabs.select",
    "sync.status",
    "sync.trigger",
    "agents.list",
    "agents.send",
    "settings.get",
    "settings.set",
    "extensions.list",
    "extensions.toggle",
    "extensions.runCommand",
    "backups.list",
    "backups.create",
    "io.formats",
    "io.exportPlan",
    "projects.list",
];

// ---- Structured RPC error -----------------------------------------------------------------------

/// Structured error returned by [`crate::AppShell::handle_rpc`] and
/// [`crate::AppShell::handle_rpc_json`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RpcError {
    pub code: String,
    pub message: String,
}

impl RpcError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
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

    pub fn not_found(what: impl Into<String>) -> Self {
        Self::new("not_found", what)
    }

    pub fn io(detail: impl Into<String>) -> Self {
        Self::new("io_error", detail)
    }

    pub fn internal(detail: impl Into<String>) -> Self {
        Self::new("internal_error", detail)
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
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutlineStyle {
    #[default]
    Dots,
    Lines,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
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
#[serde(rename_all = "camelCase")]
pub enum DestinationKind {
    #[default]
    Journal,
    Calendar,
    Tasks,
    AllPages,
    Tags,
    Graph,
    Search,
    Agents,
    Settings,
    Page,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    pub tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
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
            tag: None,
            date: None,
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
            tag: None,
            date: None,
            origin_title: None,
            origin_target: None,
        }
    }
}

// ---- Bootstrap, Theme & Vault -------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentVault {
    pub name: String,
    pub path: String,
    pub last_opened: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync_label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultStatus {
    pub open: bool,
    pub path: String,
    pub name: String,
    pub page_count: usize,
    pub recent_vaults: Vec<RecentVault>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    pub vault_path: String,
    pub vault_name: String,
    pub recent_vaults: Vec<RecentVault>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeGetCssVariablesParams {
    #[serde(default)]
    pub dark: Option<bool>,
    #[serde(default)]
    pub new_look: Option<bool>,
    #[serde(default)]
    pub accent: Option<AccentName>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppearanceParams {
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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeResponse {
    pub css_vars: BTreeMap<String, String>,
    pub dark: bool,
    pub new_look: bool,
    pub accent: AccentName,
    pub outline_style: OutlineStyle,
    pub reduce_motion: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultOpenParams {
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultCreateParams {
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultCloseResult {
    pub closed: bool,
}

// ---- Tree ---------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SystemFolderKind {
    Journals,
    Templates,
    Pages,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
#[serde(rename_all = "camelCase")]
pub struct TreeListResult {
    pub folders: Vec<TreeFolder>,
    pub favorites: Vec<TreePageRef>,
    pub recent: Vec<TreePageRef>,
    pub total_pages: usize,
    pub open_tasks: usize,
    pub overdue_tasks: usize,
}

// ---- Editor Blocks & Journal --------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MarginTickKind {
    Reminder,
    Overdue,
    Agent,
    Conflict,
    Edit,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarginTick {
    pub kind: MarginTickKind,
    pub label: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorBlock {
    pub id: String,
    pub indent: u32,
    pub text: String,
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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
#[serde(rename_all = "camelCase")]
pub struct TodaySummary {
    pub date: String,
    pub next_alarm: Option<UpcomingReminder>,
    pub overdue_count: usize,
    pub waiting_agents_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalDay {
    pub date: String,
    pub page_id: String,
    pub heading: String,
    pub short_date: String,
    pub is_today: bool,
    pub blocks: Vec<EditorBlock>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalListParams {
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub before_date: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalListResult {
    pub days: Vec<JournalDay>,
    pub total_days_with_notes: usize,
    pub today_summary: TodaySummary,
}

// ---- Pages & Properties -------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageProperty {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BacklinkItem {
    pub page_id: String,
    pub page_title: String,
    pub block_id: String,
    pub snippet: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageBacklinksResult {
    pub linked: Vec<BacklinkItem>,
    pub unlinked: Vec<BacklinkItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlineHeading {
    pub id: String,
    pub level: u8,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageOutlineResult {
    pub items: Vec<OutlineHeading>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageIdParams {
    pub page_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageWriteParams {
    pub page_id: String,
    pub content: String,
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageCreateParams {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub folder_id: Option<String>,
    #[serde(default)]
    pub mode: Option<NoteMode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageRenameParams {
    pub page_id: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageDeleteResult {
    pub deleted: bool,
    pub page_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageToggleFavoriteResult {
    pub page_id: String,
    pub favorite: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageSetPropertyParams {
    pub page_id: String,
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageDeletePropertyParams {
    pub page_id: String,
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PagePropertiesResult {
    pub properties: Vec<PageProperty>,
}

// ---- Editor Commands ----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MoveDirection {
    Up,
    Down,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum EditorCommand {
    #[serde(rename_all = "camelCase")]
    AppendBlock {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        indent: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        is_task: Option<bool>,
    },
    #[serde(rename_all = "camelCase")]
    UpdateBlock {
        block_id: String,
        text: String,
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
    },
    #[serde(rename_all = "camelCase")]
    SplitBlock {
        block_id: String,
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
    Undo,
    Redo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorOpenParams {
    pub page_id: String,
    #[serde(default)]
    pub mode: Option<NoteMode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorCommandParams {
    pub page_id: String,
    pub command: EditorCommand,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorStateResult {
    pub page_id: String,
    pub mode: NoteMode,
    pub blocks: Vec<EditorBlock>,
    pub source: String,
}

// ---- Tasks --------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskPriority {
    High,
    Medium,
    Low,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskSectionKey {
    Overdue,
    Today,
    Tomorrow,
    ThisWeek,
    Later,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskFilter {
    #[default]
    All,
    Overdue,
    Today,
    Reminder,
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskItem {
    pub id: String,
    pub text: String,
    pub done: bool,
    pub section: TaskSectionKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overdue: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminder_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurrence_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<TaskPriority>,
    pub tags: Vec<String>,
    pub page_id: String,
    pub page_title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskSection {
    pub key: TaskSectionKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_range: Option<String>,
    pub items: Vec<TaskItem>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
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
#[serde(rename_all = "camelCase")]
pub struct TasksListParams {
    #[serde(default)]
    pub filter: Option<TaskFilter>,
    #[serde(default)]
    pub query: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TasksListResult {
    pub sections: Vec<TaskSection>,
    pub counts: TaskCounts,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TasksToggleParams {
    pub task_id: String,
    #[serde(default)]
    pub done: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TasksAddParams {
    pub text: String,
    #[serde(default)]
    pub due: Option<String>,
    #[serde(default)]
    pub reminder: Option<String>,
    #[serde(default)]
    pub priority: Option<TaskPriority>,
    #[serde(default)]
    pub page_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskMutationResult {
    pub task: TaskItem,
    pub counts: TaskCounts,
}

// ---- Calendar -----------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CalendarViewMode {
    #[default]
    Month,
    Week,
    Agenda,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CalendarItemKind {
    Event,
    Task,
    Reminder,
    Alarm,
    Overdue,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarRangeParams {
    pub start: String,
    pub end: String,
    #[serde(default)]
    pub view: Option<CalendarViewMode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarRangeResult {
    pub start: String,
    pub end: String,
    pub today: String,
    pub items: Vec<CalendarItem>,
}

// ---- Search, Tags & Graph -----------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchResultKind {
    Page,
    Block,
    Task,
    Journal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchQueryParams {
    pub query: String,
    #[serde(default)]
    pub semantic: Option<bool>,
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchQueryResult {
    pub query: String,
    pub total: usize,
    pub results: Vec<SearchResult>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagEntry {
    pub name: String,
    pub count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    pub page_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagsListResult {
    pub tags: Vec<TagEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphNode {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_today: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_journal: Option<bool>,
    pub connections: usize,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphEdge {
    pub source: String,
    pub target: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphDataParams {
    #[serde(default)]
    pub center_page_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphDataResult {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
}

// ---- Commands & Tabs ----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CommandGroup {
    Recent,
    GoTo,
    Create,
    Appearance,
    Actions,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
#[serde(rename_all = "camelCase")]
pub struct CommandsListParams {
    #[serde(default)]
    pub query: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandsListResult {
    pub commands: Vec<CommandEntry>,
    pub recent_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandsRunParams {
    pub command_id: String,
    #[serde(default)]
    pub argument: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandRunResult {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub navigate: Option<NavigateTarget>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabItem {
    pub id: String,
    pub title: String,
    pub target: NavigateTarget,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabsState {
    pub tabs: Vec<TabItem>,
    pub active_tab_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabsOpenParams {
    pub target: NavigateTarget,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub activate: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabIdParams {
    pub tab_id: String,
}

// ---- Sync, Agents & Settings --------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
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
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    pub state: SyncStateKind,
    pub last_synced_at: String,
    pub conflict_count: usize,
    pub provider: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentThreadState {
    #[default]
    Idle,
    Working,
    Waiting,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentMode {
    #[default]
    Notes,
    Plan,
    Build,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentPlanStepStatus {
    Pending,
    Active,
    Done,
    Waiting,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentPlanStep {
    pub id: String,
    pub label: String,
    pub status: AgentPlanStepStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentApprovalDecisionKind {
    Once,
    Always,
    Reject,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
#[serde(rename_all = "lowercase")]
pub enum AgentMessageRole {
    User,
    Assistant,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentMessage {
    pub id: String,
    pub role: AgentMessageRole,
    pub text: String,
    pub timestamp: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_log: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<Vec<AgentPlanStep>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval: Option<AgentApproval>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed_files: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkedDeviceKind {
    Desktop,
    Laptop,
    Phone,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
#[serde(rename_all = "camelCase")]
pub struct AgentsListResult {
    pub threads: Vec<AgentThread>,
    pub waiting_count: usize,
    pub running_count: usize,
    pub devices: Vec<LinkedDevice>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentApprovalDecision {
    pub approval_id: String,
    pub decision: AgentApprovalDecisionKind,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentsSendResult {
    pub thread: AgentThread,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettingsSnapshot {
    pub language: UiLanguage,
    pub dark: bool,
    pub new_look: bool,
    pub accent: AccentName,
    pub outline_style: OutlineStyle,
    pub reduce_motion: bool,
    pub default_note_mode: NoteMode,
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
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSetParams {
    pub patch: AppSettingsPatch,
}

// ---- Phase 9 M2 Extensions: Extensions, Backups, IO & Projects ----------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionCommandRef {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionSummary {
    pub id: String,
    pub name: String,
    pub description: String,
    pub enabled: bool,
    pub built_in: bool,
    pub trusted: bool,
    pub commands: Vec<ExtensionCommandRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionsListResult {
    pub extensions: Vec<ExtensionSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionsToggleParams {
    pub id: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionsToggleResult {
    pub extension: ExtensionSummary,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionsRunCommandParams {
    pub extension_id: String,
    pub command_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionsRunCommandResult {
    pub ok: bool,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupEntry {
    pub name: String,
    pub created_at: String,
    pub size_bytes: u64,
    pub complete: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupsListResult {
    pub enabled: bool,
    pub folder: String,
    pub keep: i32,
    pub backups: Vec<BackupEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupsCreateResult {
    pub created: bool,
    pub backup: Option<BackupEntry>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IoFormatEntry {
    pub id: String,
    pub name: String,
    pub extensions: Vec<String>,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IoFormatsResult {
    pub import_formats: Vec<IoFormatEntry>,
    pub export_formats: Vec<IoFormatEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IoExportPlanParams {
    pub format: String,
    #[serde(default)]
    pub scope: Option<String>,
    #[serde(default)]
    pub page_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IoExportPlanResult {
    pub file_count: usize,
    pub preview_path: String,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
#[serde(rename_all = "camelCase")]
pub struct ProjectsListResult {
    pub projects: Vec<CodeProjectSummary>,
}

// ---- Reactive Shell Events ----------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VaultChangeReason {
    Opened,
    Created,
    Closed,
    Pages,
    Tasks,
    Journal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToastTone {
    Neutral,
    Success,
    Warning,
    Danger,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    },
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
