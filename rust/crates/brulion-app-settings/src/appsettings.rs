//! Device-local application settings (`src/app/shell/appsettings.h`, `appsettings.cpp`).
//!
//! Persisted through a lent [`SettingsStore`] (INI-compatible keys) and [`SecretsStore`]
//! (owner-only files under `<app data>/secrets/`), with filesystem/platform queries via
//! [`SettingsEnv`] and signals emitted as [`SettingsEvent`]s (`take_events()`).

use std::collections::{BTreeMap, HashMap};
use std::sync::{LazyLock, Mutex};

use brulion_log::redact::{ScopedSecret, add_secret};
use brulion_qt::{base64, clean_path as qt_clean_path, left, simplified};
use brulion_qtjson::{
    JsonFormat, Object as JsonObject, Value as JsonValue, parse as parse_json, to_json,
};
use brulion_qurl::{ParsingMode, Url};
use brulion_tr::tr;
use brulion_uilayout::{self as uilayout, Layout, Place};
use brulion_util::strings::utf16_len;
use brulion_util::unicode::{case_fold, nfc, to_lower};
use jiff::civil::DateTime;
use regex::Regex;

use crate::agents::{AgentConfig, AgentPreset, AgentRow, default_presets};
use crate::host::{MemoryEnv, MemorySecrets, SecretsStore, SettingsEnv};
use crate::nextcloud::{nextcloud_remote, nextcloud_remote_folder};
use crate::store::{MemorySettings, SettingValue, SettingsStore};
use crate::uiscale::clean_interface_scale;

/// Maximum number of recent notebooks retained (`AppSettings::MaxRecentVaults`).
pub const MAX_RECENT_VAULTS: usize = 12;

/// Server folder proposed for the first notebook set up with an account (`AppSettings::NewAccountFolder`).
pub const NEW_ACCOUNT_FOLDER: &str = "Notatki";

const DEFAULT_SERVER_FOLDER: &str = "Brulion";
const RECENT_COMMANDS_KEPT: usize = 5;
const MAX_RECENT_SEARCHES: usize = 8;
const MAX_ACP_AGENTS: usize = 20;

// ---- Setting keys (byte-for-byte identical to appsettings.cpp) ----------------------------------

const K_THEME: &str = "ui/themeMode";
const K_LANGUAGE: &str = "ui/language";
const K_FONT_SCALE: &str = "ui/fontScale";
const K_REDUCED_MOTION: &str = "ui/reducedMotion";
const K_INTERFACE_SCALE: &str = "ui/interfaceScale";
const K_ACCENT: &str = "ui/accent";
const K_CUSTOM_ACCENT: &str = "ui/customAccent";
const K_LIGHT_SURFACE: &str = "ui/lightSurface";
const K_DARK_SURFACE: &str = "ui/darkSurface";
const K_UI_FONT_FAMILY: &str = "ui/fontFamily";
const K_DENSITY: &str = "ui/density";
const K_SIDEBAR_HIDDEN: &str = "ui/sidebar/hidden";
const K_SIDEBAR_SECTIONS: &str = "ui/sidebar/sections";
const K_BOTTOM_NAV_TABS: &str = "ui/bottomNav/tabs";
const K_RAIL_ORDER: &str = "ui/rail/order";
const K_LAYOUT_FOLLOWS_NOTEBOOK: &str = "ui/layout/followNotebook";
const K_TAB_BAR: &str = "ui/tabs/bar";
const K_MORE_HIDDEN: &str = "ui/more/hidden";
const K_RAIL_EXPANDS: &str = "ui/rail/expands";
const K_NEW_LOOK: &str = "ui/newLook";
const K_OUTLINE_STYLE: &str = "ui/outlineStyle";
const K_GYM: &str = "extensions/silownia";
const K_HABITS: &str = "extensions/nawyki";
const K_ASSISTANT: &str = "extensions/asystent";
const K_FLASHCARDS: &str = "extensions/fiszki";
const K_FLASHCARDS_NEW: &str = "flashcards/newPerDay";
const K_FLASHCARDS_RETENTION: &str = "flashcards/retention";
const K_FLASHCARDS_TYPE_ANSWER: &str = "flashcards/typeAnswer";
const K_FLASHCARDS_TAGS: &str = "flashcards/tags";
const K_AI_PROVIDER: &str = "ai/provider";
const K_AI_MODEL: &str = "ai/model";
const K_AI_LOCAL_MODEL: &str = "ai/localModel";
const K_AI_BASE_URL: &str = "ai/baseUrl";
const K_ACP_AGENTS: &str = "ai/agents";
const K_MCP_SERVER_ENABLED: &str = "mcpServer/enabled";
const K_MCP_SERVER_PORT: &str = "mcpServer/port";
const K_MCP_SERVER_PUBLIC_URL: &str = "mcpServer/publicUrl";
const K_MCP_SERVER_READ_ONLY: &str = "mcpServer/readOnly";
const K_ACP_SHARE: &str = "ai/share";
const K_ACP_SHARE_ADDRESS: &str = "ai/shareAddress";
const K_ACP_SHARE_TRUST: &str = "ai/shareTrust";
const K_CHAT_HOOKS: &str = "ai/hooks";
const K_CHAT_HOOKS_ADDRESS: &str = "ai/hooksAddress";
const K_CHAT_HOOKS_PORT: &str = "ai/hooksPort";
const K_CHAT_HOOKS_PUBLIC_URL: &str = "ai/hooksPublicUrl";
const K_AI_CHAT_NOTIFY: &str = "ai/chatNotify";
const K_AI_CHAT_AUTO_ARCHIVE: &str = "ai/chatAutoArchive";
const K_CODE_AUTO_SETTLE: &str = "code/autoSettle";
const K_CODE_WORKTREE_CLEANUP: &str = "code/worktreeCleanup";
const K_CODE_WORKTREE_IDLE: &str = "code/worktreeIdle";
const K_AI_DEFAULT_PARTNER: &str = "ai/defaultPartner";
const K_AI_AGENT_NOTIFY: &str = "ai/agentNotify";
const K_AI_QUESTION_ALARM: &str = "ai/questionAlarm";
const K_EXTENSIONS_NOTIFY: &str = "extensions/notify";
const K_APP_MODE: &str = "ui/mode";
const K_CHAT_TOOL_CALLS: &str = "ai/chatToolCalls";
const K_EDITOR_FONT: &str = "editor/font";
const K_EDITOR_FONT_FAMILY: &str = "editor/fontFamily";
const K_EDITOR_MONO_FAMILY: &str = "editor/monoFamily";
const K_EDITOR_LINE_SPACING: &str = "editor/lineSpacing";
const K_EDITOR_FONT_SIZE: &str = "editor/fontSize";
const K_EDITOR_WIDTH: &str = "editor/maxWidth";
const K_EDITOR_SOURCE: &str = "editor/sourceMode";
const K_PROPERTIES_EXPANDED: &str = "editor/propertiesExpanded";
const K_WEB_PICTURES: &str = "editor/webPicturesShown";
const K_PICTURE_FRAMES: &str = "editor/pictureFrames";
const K_LIGHT_PICTURE_BACKING: &str = "editor/lightPictureBacking";
const K_CODE_LINE_NUMBERS: &str = "editor/codeLineNumbers";
const K_TERMINAL_ATRAMENT: &str = "code/terminalAtrament";
const K_SPELL_CHECK: &str = "spelling/enabled";
const K_EDITOR_ATRAMENT: &str = "editor/atrament";
const K_VIEWS_ATRAMENT: &str = "views/atrament";
const K_TASK_STATUS_HISTORY: &str = "tasks/statusHistory";
const K_SPELL_LANGUAGES: &str = "spelling/languages";
const K_SPELL_WHOLE_PAGE: &str = "spelling/wholePage";
const K_SAVE_MEMORY: &str = "performance/saveMemory";
const K_SPELLING_WORDS: &str = "spelling/words";
const K_RECENT_COMMANDS: &str = "ui/palette/recent";
const K_ATTACHMENT_SEARCH: &str = "search/attachments";
const K_ATTACHMENT_OCR: &str = "search/ocr";
const K_ATTACHMENT_OCR_LANGUAGES: &str = "search/ocrLanguages";
const K_EXPORT_WEB_PICTURES: &str = "export/webPictures";
const K_WORD_COUNT: &str = "editor/wordCountShown";
const K_FOCUS_MODE: &str = "ui/focusMode";
const K_READING_MODE: &str = "ui/readingMode";
const K_TYPEWRITER: &str = "editor/typewriterScrolling";
const K_VIM_MODE: &str = "editor/vimMode";
const K_SHORTCUTS: &str = "shortcuts";
const K_INTRO_DONE: &str = "app/introDone";
const K_NEW_NOTEBOOK_CONFIG: &str = "app/newNotebookConfig";
const K_CURRENT_VAULT: &str = "vaults/current";
const K_RECENT_VAULTS: &str = "vaults/recent";
const K_FOLLOW_OUTSIDE_LINKS: &str = "vaults/followOutsideLinks";
const K_OUTSIDE_LINKS_CHECKED: &str = "vaults/outsideLinksChecked";
const K_CLOSE_TO_TRAY: &str = "app/closeToTray";
const K_TRAY_CLICK: &str = "app/trayClick";
const K_REMINDERS_ENABLED: &str = "reminders/enabled";
const K_SNOOZE: &str = "reminders/snoozeMinutes";
const K_ALARM_RING: &str = "reminders/alarmRingMinutes";
const K_NOTIFY_MISSED: &str = "reminders/notifyMissed";
const K_NC_URL: &str = "sync/nextcloud/url";
const K_NC_USER: &str = "sync/nextcloud/user";
const K_NC_SHARED_ENABLED: &str = "sync/nextcloud/enabled";
const K_NC_SHARED_FOLDER: &str = "sync/nextcloud/folder";
const K_NC_SHARED_OWNER: &str = "sync/nextcloud/sharedOwner";
const K_NC_NOTEBOOKS: &str = "sync/nextcloud/notebooks";
const K_SYNC_INTERVAL: &str = "sync/intervalMinutes";
const K_DEVICE_FOLDERS: &str = "sync/folder/notebooks";
const K_RECENT_SEARCHES: &str = "search/recent";

// Allowed values for enum-like text settings (first entry is always the default).
const THEME_CHOICES: &[&str] = &["system", "dark", "light"];
const ACCENT_CHOICES: &[&str] = &[
    "coral", "red", "blue", "green", "teal", "violet", "graphite", "custom",
];
const LIGHT_SURFACE_CHOICES: &[&str] = &["paper", "white"];
const DARK_SURFACE_CHOICES: &[&str] = &["graphite", "ink", "black", "slate"];
const DENSITY_CHOICES: &[&str] = &["comfortable", "compact"];
const EDITOR_FONT_CHOICES: &[&str] = &["sans", "serif"];
const OUTLINE_STYLE_CHOICES: &[&str] = &["dots", "lines"];
const LINE_SPACING_CHOICES: &[&str] = &["normal", "compact", "relaxed"];
const SPELL_LANGUAGE_CHOICES: &[&str] = &["auto", "pl", "en", "pl,en", "en,pl"];
const WEB_PICTURE_EXPORT_CHOICES: &[&str] = &["link", "include"];
const TRAY_CLICK_CHOICES: &[&str] = &["calendar", "window"];
const CHAT_TOOL_CALLS_CHOICES: &[&str] = &["folded", "all", "hideFinished", "hideAll"];

const BOTTOM_NAV_SLOTS: usize = 5;

/// A recent notebook entry stored under `"vaults/recent"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentVaultEntry {
    pub path: String,
    pub name: String,
    pub last_opened: String,
}

/// A notebook's link to a folder on this device (`AppSettings::DeviceFolderLink`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DeviceFolderLink {
    /// Android tree URI or local folder path (`""` means unlinked).
    pub address: String,
    pub name: String,
    /// Storage location (`"primary:Syncthing/Notatki"`, `"1A2B-3C4D:Notatki"`, or a path).
    pub place: String,
}

impl DeviceFolderLink {
    pub fn is_empty(&self) -> bool {
        self.address.is_empty()
    }
}

/// Flashcards settings packaged for the built-in extension (`AppSettings::flashcardsSettings`).
#[derive(Debug, Clone, PartialEq)]
pub struct FlashcardsSettings {
    pub tags: String,
    pub new_per_day: i32,
    pub retention: f64,
    pub type_answer: bool,
}

/// Events replacing `AppSettings`'s Qt signals (collected via [`AppSettings::take_events`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsEvent {
    IntroDoneChanged,
    NewNotebookConfigChanged,
    ThemeModeChanged,
    LanguageChanged,
    FontScaleChanged,
    ReducedMotionChanged,
    InterfaceScaleChanged,
    AccentChanged,
    SurfacesChanged,
    FontFamiliesChanged,
    DensityChanged,
    SidebarHiddenChanged,
    SidebarSectionsChanged,
    BottomNavTabsChanged,
    RailOrderChanged,
    LayoutFollowsNotebookChanged,
    TabBarChanged,
    MoreHiddenChanged,
    RailExpandsChanged,
    NewLookChanged,
    OutlineStyleChanged,
    GymEnabledChanged,
    HabitsEnabledChanged,
    AssistantEnabledChanged,
    FlashcardsEnabledChanged,
    FlashcardsSettingsChanged,
    AiChanged,
    AcpAgentsChanged,
    McpServerChanged,
    AcpShareChanged,
    ChatHooksChanged,
    AiChatNotifyChanged,
    AiDefaultPartnerChanged,
    AiAgentNotifyChanged,
    AiQuestionAlarmChanged,
    ExtensionsNotifyChanged,
    AppModeChanged,
    AiChatAutoArchiveChanged,
    CodeAutoSettleChanged,
    CodeWorktreeCleanupChanged,
    CodeWorktreeIdleChanged,
    ChatToolCallsChanged,
    EditorLineSpacingChanged,
    EditorFontChanged,
    EditorFontSizeChanged,
    EditorWidthChanged,
    EditorSourceModeChanged,
    PropertiesExpandedChanged,
    WebPicturesShownChanged,
    PictureFramesChanged,
    LightPictureBackingChanged,
    CodeLineNumbersChanged,
    TerminalAtramentChanged,
    ExportWebPicturesChanged,
    EditorAtramentChanged,
    ViewsAtramentChanged,
    SpellCheckChanged,
    TaskStatusHistoryChanged,
    SpellLanguagesChanged,
    SpellWholePageChanged,
    SaveMemoryChanged,
    SpellingWordsChanged,
    RecentCommandsChanged,
    AttachmentSearchChanged,
    WordCountShownChanged,
    FocusModeChanged,
    ReadingModeChanged,
    TypewriterScrollingChanged,
    VimModeChanged,
    CurrentVaultChanged,
    RecentVaultsChanged,
    FollowsOutsideLinksChanged,
    CloseToTrayChanged,
    TrayClickChanged,
    RemindersEnabledChanged,
    SnoozeMinutesChanged,
    AlarmRingMinutesChanged,
    NotifyMissedChanged,
    NextcloudChanged,
    NextcloudPasswordChanged,
    DeviceFolderChanged,
    ValueChanged(String),
}

struct NotebookSync {
    id: String,
    path: String,
    enabled: bool,
    has_folder: bool,
    folder: String,
}

/// Device-local preferences of Brulion (`src/app/shell/appsettings.h`).
#[derive(Debug)]
pub struct AppSettings {
    store: Box<dyn SettingsStore>,
    secrets: Box<dyn SecretsStore>,
    env: Box<dyn SettingsEnv>,
    events: Vec<SettingsEvent>,
    password_secret: Mutex<ScopedSecret<'static>>,
    ai_key_secret: Mutex<ScopedSecret<'static>>,
    mcp_password_secret: Mutex<ScopedSecret<'static>>,
}

impl AppSettings {
    /// Creates `AppSettings` backed by `store`, `secrets`, and `env`.
    /// Immediately adopts any 0.3.1–0.3.5 legacy notebook keys for the current vault.
    pub fn new(
        store: impl SettingsStore + 'static,
        secrets: impl SecretsStore + 'static,
        env: impl SettingsEnv + 'static,
    ) -> Self {
        let mut s = Self {
            store: Box::new(store),
            secrets: Box::new(secrets),
            env: Box::new(env),
            events: Vec::new(),
            password_secret: Mutex::new(ScopedSecret::new("")),
            ai_key_secret: Mutex::new(ScopedSecret::new("")),
            mcp_password_secret: Mutex::new(ScopedSecret::new("")),
        };
        let current = s.current_vault();
        s.adopt_notebook_keys(&current);
        s
    }

    /// Creates an in-memory `AppSettings` instance for tests.
    pub fn in_memory() -> Self {
        Self::new(
            MemorySettings::new(),
            MemorySecrets::default(),
            MemoryEnv::new(),
        )
    }

    /// Drains all emitted [`SettingsEvent`]s in emission order.
    pub fn take_events(&mut self) -> Vec<SettingsEvent> {
        std::mem::take(&mut self.events)
    }

    fn emit(&mut self, event: SettingsEvent) {
        self.events.push(event);
    }

    fn store_value<T>(&mut self, key: &str, value: T, current: &T) -> bool
    where
        T: PartialEq + Into<SettingValue>,
    {
        let changed = value != *current;
        if !changed && self.store.contains(key) {
            return false;
        }
        self.store.set(key, value.into());
        changed
    }

    fn raw_string(&self, key: &str) -> String {
        self.store
            .get(key)
            .map(|v| v.to_qstring())
            .unwrap_or_default()
    }

    fn raw_string_or(&self, key: &str, fallback: &str) -> String {
        self.store
            .get(key)
            .map(|v| v.to_qstring())
            .unwrap_or_else(|| fallback.to_owned())
    }

    fn raw_bool(&self, key: &str, default: bool) -> bool {
        self.store
            .get(key)
            .map_or(default, |v| v.to_bool_qt(default))
    }

    fn raw_stored_list(&self, key: &str) -> Vec<String> {
        self.store
            .get(key)
            .map(|v| v.to_stored_list())
            .unwrap_or_default()
    }

    // ---- Path & notebook id helpers -------------------------------------------------------------

    fn clean_path(&self, path: &str) -> String {
        clean_path_for(path, self.env.on_windows())
    }

    fn absolute_path(&self, path: &str) -> String {
        let clean = self.clean_path(path);
        if clean.is_empty() {
            return String::new();
        }
        self.env.absolute_path(&clean)
    }

    fn notebook_id(&self, notebook: &str) -> String {
        let clean = self.clean_path(notebook);
        if clean.is_empty() {
            return String::new();
        }
        id_for_path(self.env.as_ref(), &clean)
    }

    fn legacy_notebook_id(&self, notebook: &str) -> String {
        let clean = self.clean_path(notebook);
        if clean.is_empty() {
            String::new()
        } else {
            brulion_text::fnv1a64_hex(clean.as_bytes())
        }
    }

    fn record_path(&mut self, id: &str, notebook: &str) {
        let path_key = group_key(id, "path");
        let path = self.absolute_path(notebook);
        if self.raw_string(&path_key) != path {
            self.store.set(&path_key, SettingValue::String(path));
        }
    }

    // ---- General --------------------------------------------------------------------------------

    pub fn theme_mode(&self) -> String {
        one_of(&self.raw_string(K_THEME), THEME_CHOICES)
    }

    pub fn set_theme_mode(&mut self, mode: &str) {
        let v = one_of(mode, THEME_CHOICES);
        let cur = self.theme_mode();
        if self.store_value(K_THEME, v, &cur) {
            self.emit(SettingsEvent::ThemeModeChanged);
        }
    }

    pub fn language(&self) -> String {
        brulion_dates::ui_language(&self.raw_string(K_LANGUAGE)).to_owned()
    }

    pub fn set_language(&mut self, language: &str) {
        let v = brulion_dates::ui_language(language).to_owned();
        let cur = self.language();
        if self.store_value(K_LANGUAGE, v, &cur) {
            self.emit(SettingsEvent::LanguageChanged);
        }
    }

    pub fn font_scale(&self) -> f64 {
        self.store
            .get(K_FONT_SCALE)
            .and_then(|v| v.to_f64())
            .map_or(1.0, clean_font_scale)
    }

    pub fn set_font_scale(&mut self, scale: f64) {
        let v = clean_font_scale(scale);
        let cur = self.font_scale();
        if self.store_value(K_FONT_SCALE, v, &cur) {
            self.emit(SettingsEvent::FontScaleChanged);
        }
    }

    pub fn interface_scale(&self) -> f64 {
        self.store
            .get(K_INTERFACE_SCALE)
            .and_then(|v| v.to_f64())
            .map_or(0.0, clean_interface_scale)
    }

    pub fn set_interface_scale(&mut self, scale: f64) {
        let v = clean_interface_scale(scale);
        let cur = self.interface_scale();
        if self.store_value(K_INTERFACE_SCALE, v, &cur) {
            self.emit(SettingsEvent::InterfaceScaleChanged);
        }
    }

    pub fn reduced_motion(&self) -> bool {
        self.raw_bool(K_REDUCED_MOTION, false)
    }

    pub fn set_reduced_motion(&mut self, on: bool) {
        let cur = self.reduced_motion();
        if self.store_value(K_REDUCED_MOTION, on, &cur) {
            self.emit(SettingsEvent::ReducedMotionChanged);
        }
    }

    // ---- Appearance -----------------------------------------------------------------------------

    /// Ids for `sidebar_hidden`: navigation entries followed by sections.
    pub fn sidebar_items() -> Vec<String> {
        [
            "journals",
            "calendar",
            "tasks",
            "habits",
            "gym",
            "flashcards",
            "allPages",
            "tags",
            "graph",
            "search",
            "favorites",
            "recent",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect()
    }

    /// Sidebar page section ids in default order.
    pub fn sidebar_section_ids() -> Vec<String> {
        ["pages", "favorites", "recent"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect()
    }

    /// Views available in bottom navigation.
    pub fn bottom_nav_views() -> Vec<String> {
        [
            "journals",
            "calendar",
            "search",
            "tasks",
            "habits",
            "gym",
            "flashcards",
            "allPages",
            "tags",
            "graph",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect()
    }

    /// Default five bottom navigation tabs.
    pub fn default_bottom_nav_tabs() -> Vec<String> {
        ["journals", "allPages", "search", "tasks", "calendar"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect()
    }

    pub fn rail_order(&self) -> Vec<String> {
        clean_rail(&self.raw_stored_list(K_RAIL_ORDER))
    }

    pub fn set_rail_order(&mut self, order: &[String]) {
        let v = clean_rail(order);
        let cur = self.rail_order();
        if self.store_value(K_RAIL_ORDER, v, &cur) {
            self.emit(SettingsEvent::RailOrderChanged);
        }
    }

    pub fn layout_follows_notebook(&self) -> bool {
        self.raw_bool(K_LAYOUT_FOLLOWS_NOTEBOOK, false)
    }

    pub fn set_layout_follows_notebook(&mut self, on: bool) {
        let cur = self.layout_follows_notebook();
        if self.store_value(K_LAYOUT_FOLLOWS_NOTEBOOK, on, &cur) {
            self.emit(SettingsEvent::LayoutFollowsNotebookChanged);
        }
    }

    pub fn tab_bar(&self) -> bool {
        self.raw_bool(K_TAB_BAR, true)
    }

    pub fn set_tab_bar(&mut self, on: bool) {
        let cur = self.tab_bar();
        if self.store_value(K_TAB_BAR, on, &cur) {
            self.emit(SettingsEvent::TabBarChanged);
        }
    }

    pub fn more_hidden(&self) -> Vec<String> {
        let known = uilayout::default_vocabulary()
            .get("more")
            .cloned()
            .unwrap_or_default();
        let stored = self
            .store
            .get(K_MORE_HIDDEN)
            .map(|v| v.to_string_list())
            .unwrap_or_default();
        let mut out = Vec::new();
        for id in stored {
            if known.contains(&id) && !out.contains(&id) {
                out.push(id);
            }
        }
        out
    }

    pub fn set_more_hidden(&mut self, ids: &[String]) {
        let known = uilayout::default_vocabulary()
            .get("more")
            .cloned()
            .unwrap_or_default();
        let mut clean = Vec::new();
        for id in ids {
            if known.contains(id) && !clean.contains(id) {
                clean.push(id.clone());
            }
        }
        if clean == self.more_hidden() {
            return;
        }
        self.store
            .set(K_MORE_HIDDEN, SettingValue::StringList(clean));
        self.emit(SettingsEvent::MoreHiddenChanged);
    }

    pub fn more_shown(&self, id: &str) -> bool {
        !self.more_hidden().iter().any(|x| x == id)
    }

    pub fn more_items(&self) -> Vec<String> {
        let hidden = self.more_hidden();
        let known = uilayout::default_vocabulary()
            .get("more")
            .cloned()
            .unwrap_or_default();
        known
            .into_iter()
            .map(|id| {
                if hidden.contains(&id) {
                    format!("-{id}")
                } else {
                    id
                }
            })
            .collect()
    }

    pub fn rail_views(&self) -> Vec<String> {
        let order = self.rail_order();
        let active = if order.is_empty() {
            default_rail()
        } else {
            order
        };
        let mut out = vec!["code".to_owned()];
        for item in active.into_iter().chain(default_rail()) {
            if item != "|" && !out.contains(&item) {
                out.push(item);
            }
        }
        out
    }

    pub fn rail_group(&self, view: &str) -> i32 {
        let order = self.rail_order();
        let active = if order.is_empty() {
            default_rail()
        } else {
            order
        };
        let mut group = 0i32;
        for item in &active {
            if item == view {
                return group;
            }
            if item == "|" {
                group += 1;
            }
        }
        if view == "code" { 0 } else { group + 1 }
    }

    pub fn layout_text(&self) -> String {
        let hidden = self.sidebar_hidden();
        let marked = |item: &str| {
            if hidden.iter().any(|h| h == item) {
                format!("-{item}")
            } else {
                item.to_owned()
            }
        };
        let order = self.rail_order();
        let active = if order.is_empty() {
            default_rail()
        } else {
            order
        };
        let mut rail = Vec::new();
        for item in &active {
            if item == "|" {
                rail.push("|".to_owned());
            } else {
                rail.push(marked(item));
            }
        }
        let mut first = true;
        for view in self.rail_views().into_iter().skip(1) {
            if active.contains(&view) {
                continue;
            }
            if first {
                first = false;
                rail.push("|".to_owned());
            }
            rail.push(marked(&view));
        }
        let panel = self
            .sidebar_sections()
            .into_iter()
            .map(|s| marked(&s))
            .collect();
        let layout = Layout {
            places: vec![
                Place {
                    name: "rail".to_owned(),
                    items: rail,
                },
                Place {
                    name: "panel".to_owned(),
                    items: panel,
                },
                Place {
                    name: "bottom".to_owned(),
                    items: self.bottom_nav_tabs(),
                },
                Place {
                    name: "tabs".to_owned(),
                    items: vec![if self.tab_bar() { "bar" } else { "-bar" }.to_owned()],
                },
                Place {
                    name: "more".to_owned(),
                    items: self.more_items(),
                },
            ],
            warnings: Vec::new(),
        };
        uilayout::print(&layout)
    }

    pub fn apply_layout_text(&mut self, text: &str) -> Vec<String> {
        let layout = uilayout::parse(text);
        let mut hidden = self.sidebar_hidden();
        let mut take = |items: &[String]| {
            let mut names = Vec::with_capacity(items.len());
            for item in items {
                let (off, name) = match item.strip_prefix('-') {
                    Some(rest) => (true, rest),
                    None => (false, item.as_str()),
                };
                names.push(name.to_owned());
                hidden.retain(|h| h != name);
                if off {
                    hidden.push(name.to_owned());
                }
            }
            names
        };
        if let Some(rail) = layout.place("rail") {
            let names = take(&rail.items);
            self.set_rail_order(&names);
        }
        if let Some(panel) = layout.place("panel") {
            let names = take(&panel.items);
            self.set_sidebar_sections(&names);
        }
        if layout.place("bottom").is_some() {
            let shown = uilayout::shown(&layout, "bottom", &[]);
            self.set_bottom_nav_tabs(&shown);
        }
        if let Some(tabs) = layout.place("tabs") {
            self.set_tab_bar(!tabs.items.iter().any(|i| i == "-bar"));
        }
        if let Some(more) = layout.place("more") {
            let mut hidden_more = self.more_hidden();
            for item in &more.items {
                if let Some(name) = item.strip_prefix('-') {
                    hidden_more.retain(|h| h != name);
                    hidden_more.push(name.to_owned());
                } else {
                    hidden_more.retain(|h| h != item);
                }
            }
            self.set_more_hidden(&hidden_more);
        }
        self.set_sidebar_hidden(&hidden);
        layout.warnings
    }

    /// Cleans a font family name: trimmed, at most 128 UTF-16 code units, no control or line /
    /// paragraph separator characters.
    pub fn clean_font_family(family: &str) -> String {
        let v = family.trim();
        if utf16_len(v) > 128 {
            return String::new();
        }
        for c in v.chars() {
            if c.is_control() || c == '\u{2028}' || c == '\u{2029}' {
                return String::new();
            }
        }
        v.to_owned()
    }

    pub fn accent_color(&self) -> String {
        one_of(&self.raw_string(K_ACCENT), ACCENT_CHOICES)
    }

    pub fn set_accent_color(&mut self, name: &str) {
        let v = one_of(name, ACCENT_CHOICES);
        let cur = self.accent_color();
        if self.store_value(K_ACCENT, v, &cur) {
            self.emit(SettingsEvent::AccentChanged);
        }
    }

    pub fn custom_accent(&self) -> String {
        clean_color(&self.raw_string(K_CUSTOM_ACCENT))
    }

    pub fn set_custom_accent(&mut self, color: &str) {
        let v = clean_color(color);
        let cur = self.custom_accent();
        if self.store_value(K_CUSTOM_ACCENT, v, &cur) {
            self.emit(SettingsEvent::AccentChanged);
        }
    }

    pub fn light_surface(&self) -> String {
        one_of(&self.raw_string(K_LIGHT_SURFACE), LIGHT_SURFACE_CHOICES)
    }

    pub fn set_light_surface(&mut self, name: &str) {
        let v = one_of(name, LIGHT_SURFACE_CHOICES);
        let cur = self.light_surface();
        if self.store_value(K_LIGHT_SURFACE, v, &cur) {
            self.emit(SettingsEvent::SurfacesChanged);
        }
    }

    pub fn dark_surface(&self) -> String {
        one_of(&self.raw_string(K_DARK_SURFACE), DARK_SURFACE_CHOICES)
    }

    pub fn set_dark_surface(&mut self, name: &str) {
        let v = one_of(name, DARK_SURFACE_CHOICES);
        let cur = self.dark_surface();
        if self.store_value(K_DARK_SURFACE, v, &cur) {
            self.emit(SettingsEvent::SurfacesChanged);
        }
    }

    pub fn ui_font_family(&self) -> String {
        Self::clean_font_family(&self.raw_string(K_UI_FONT_FAMILY))
    }

    pub fn set_ui_font_family(&mut self, family: &str) {
        let v = Self::clean_font_family(family);
        let cur = self.ui_font_family();
        if self.store_value(K_UI_FONT_FAMILY, v, &cur) {
            self.emit(SettingsEvent::FontFamiliesChanged);
        }
    }

    pub fn density(&self) -> String {
        one_of(&self.raw_string(K_DENSITY), DENSITY_CHOICES)
    }

    pub fn set_density(&mut self, density: &str) {
        let v = one_of(density, DENSITY_CHOICES);
        let cur = self.density();
        if self.store_value(K_DENSITY, v, &cur) {
            self.emit(SettingsEvent::DensityChanged);
        }
    }

    pub fn sidebar_hidden(&self) -> Vec<String> {
        known_ids(
            &self.raw_stored_list(K_SIDEBAR_HIDDEN),
            &Self::sidebar_items(),
        )
    }

    pub fn set_sidebar_hidden(&mut self, ids: &[String]) {
        let v = known_ids(ids, &Self::sidebar_items());
        let cur = self.sidebar_hidden();
        if self.store_value(K_SIDEBAR_HIDDEN, v, &cur) {
            self.emit(SettingsEvent::SidebarHiddenChanged);
        }
    }

    pub fn set_sidebar_item_shown(&mut self, id: &str, shown: bool) {
        let mut hidden = self.sidebar_hidden();
        hidden.retain(|x| x != id);
        if !shown {
            hidden.push(id.to_owned());
        }
        self.set_sidebar_hidden(&hidden);
    }

    pub fn sidebar_sections(&self) -> Vec<String> {
        normalized_sections(&self.raw_stored_list(K_SIDEBAR_SECTIONS))
    }

    pub fn set_sidebar_sections(&mut self, ids: &[String]) {
        let v = normalized_sections(ids);
        let cur = self.sidebar_sections();
        if self.store_value(K_SIDEBAR_SECTIONS, v, &cur) {
            self.emit(SettingsEvent::SidebarSectionsChanged);
        }
    }

    pub fn move_sidebar_section(&mut self, id: &str, delta: i32) {
        let mut sections = self.sidebar_sections();
        let Some(from) = sections.iter().position(|s| s == id) else {
            return;
        };
        if delta == 0 {
            return;
        }
        let step: isize = if delta < 0 { -1 } else { 1 };
        let to = from as isize + step;
        if to < 0 || to as usize >= sections.len() {
            return;
        }
        sections.swap(from, to as usize);
        self.set_sidebar_sections(&sections);
    }

    pub fn bottom_nav_tabs(&self) -> Vec<String> {
        let stored = self.raw_stored_list(K_BOTTOM_NAV_TABS);
        if stored == ["journals", "calendar", "search", "tasks"] {
            return Self::default_bottom_nav_tabs();
        }
        normalized_tabs(&stored)
    }

    pub fn nav_pill_tabs(&self) -> Vec<String> {
        let tabs = self.bottom_nav_tabs();
        if tabs == Self::default_bottom_nav_tabs() {
            return ["journals", "tasks", "search", "code"]
                .iter()
                .map(|s| (*s).to_owned())
                .collect();
        }
        tabs.into_iter().take(4).collect()
    }

    pub fn set_bottom_nav_tabs(&mut self, views: &[String]) {
        let v = normalized_tabs(views);
        let cur = self.bottom_nav_tabs();
        if self.store_value(K_BOTTOM_NAV_TABS, v, &cur) {
            self.emit(SettingsEvent::BottomNavTabsChanged);
        }
    }

    pub fn set_bottom_nav_tab(&mut self, index: i32, view: &str) {
        let mut tabs = self.bottom_nav_tabs();
        let valid_views = Self::bottom_nav_views();
        if index < 0 || (index as usize) >= tabs.len() || !valid_views.iter().any(|v| v == view) {
            return;
        }
        let idx = index as usize;
        if let Some(other) = tabs.iter().position(|t| t == view) {
            tabs[other] = tabs[idx].clone();
        }
        tabs[idx] = view.to_owned();
        self.set_bottom_nav_tabs(&tabs);
    }

    // ---- Extensions & AI ------------------------------------------------------------------------

    pub fn gym_enabled(&self) -> bool {
        self.raw_bool(K_GYM, false)
    }

    pub fn set_gym_enabled(&mut self, on: bool) {
        let cur = self.gym_enabled();
        if self.store_value(K_GYM, on, &cur) {
            self.emit(SettingsEvent::GymEnabledChanged);
        }
    }

    pub fn habits_enabled(&self) -> bool {
        self.raw_bool(K_HABITS, true)
    }

    pub fn set_habits_enabled(&mut self, on: bool) {
        let cur = self.habits_enabled();
        if self.store_value(K_HABITS, on, &cur) {
            self.emit(SettingsEvent::HabitsEnabledChanged);
        }
    }

    pub fn assistant_enabled(&self) -> bool {
        self.raw_bool(K_ASSISTANT, false)
    }

    pub fn set_assistant_enabled(&mut self, on: bool) {
        let cur = self.assistant_enabled();
        if self.store_value(K_ASSISTANT, on, &cur) {
            self.emit(SettingsEvent::AssistantEnabledChanged);
        }
    }

    pub fn acp_share(&self) -> bool {
        self.acp_programs_available() && self.raw_bool(K_ACP_SHARE, false)
    }

    pub fn set_acp_share(&mut self, on: bool) {
        let cur = self.acp_share();
        if self.store_value(K_ACP_SHARE, on, &cur) {
            self.emit(SettingsEvent::AcpShareChanged);
        }
    }

    pub fn acp_share_address(&self) -> String {
        self.raw_string(K_ACP_SHARE_ADDRESS).trim().to_owned()
    }

    pub fn set_acp_share_address(&mut self, address: &str) {
        let v = address.trim().to_owned();
        let cur = self.acp_share_address();
        if self.store_value(K_ACP_SHARE_ADDRESS, v, &cur) {
            self.emit(SettingsEvent::AcpShareChanged);
        }
    }

    pub fn acp_share_trust(&self) -> bool {
        self.raw_bool(K_ACP_SHARE_TRUST, true)
    }

    pub fn set_acp_share_trust(&mut self, on: bool) {
        let cur = self.acp_share_trust();
        if self.store_value(K_ACP_SHARE_TRUST, on, &cur) {
            self.emit(SettingsEvent::AcpShareChanged);
        }
    }

    pub fn chat_hooks(&self) -> bool {
        self.acp_programs_available() && self.raw_bool(K_CHAT_HOOKS, false)
    }

    pub fn set_chat_hooks(&mut self, on: bool) {
        let cur = self.chat_hooks();
        if self.store_value(K_CHAT_HOOKS, on, &cur) {
            self.emit(SettingsEvent::ChatHooksChanged);
        }
    }

    pub fn chat_hooks_address(&self) -> String {
        if self.raw_string(K_CHAT_HOOKS_ADDRESS) == "tailnet" {
            "tailnet".to_owned()
        } else {
            String::new()
        }
    }

    pub fn set_chat_hooks_address(&mut self, address: &str) {
        let v = if address.trim() == "tailnet" {
            "tailnet".to_owned()
        } else {
            String::new()
        };
        let cur = self.chat_hooks_address();
        if self.store_value(K_CHAT_HOOKS_ADDRESS, v, &cur) {
            self.emit(SettingsEvent::ChatHooksChanged);
        }
    }

    pub fn chat_hooks_port(&self) -> i32 {
        let port = self
            .store
            .get(K_CHAT_HOOKS_PORT)
            .and_then(|v| v.to_i32())
            .unwrap_or(8791);
        if (1024..=65535).contains(&port) {
            port
        } else {
            8791
        }
    }

    pub fn set_chat_hooks_port(&mut self, port: i32) {
        if !(1024..=65535).contains(&port) {
            return;
        }
        let cur = self.chat_hooks_port();
        if self.store_value(K_CHAT_HOOKS_PORT, port, &cur) {
            self.emit(SettingsEvent::ChatHooksChanged);
        }
    }

    pub fn chat_hooks_public_url(&self) -> String {
        self.raw_string(K_CHAT_HOOKS_PUBLIC_URL).trim().to_owned()
    }

    pub fn set_chat_hooks_public_url(&mut self, url: &str) {
        let clean = url.trim().trim_end_matches('/').to_owned();
        let cur = self.chat_hooks_public_url();
        if self.store_value(K_CHAT_HOOKS_PUBLIC_URL, clean, &cur) {
            self.emit(SettingsEvent::ChatHooksChanged);
        }
    }

    pub fn ai_chat_notify(&self) -> String {
        let mode = self.raw_string(K_AI_CHAT_NOTIFY);
        if mode == "always" || mode == "never" {
            mode
        } else {
            "background".to_owned()
        }
    }

    pub fn set_ai_chat_notify(&mut self, mode: &str) {
        let v = if mode == "always" || mode == "never" {
            mode.to_owned()
        } else {
            "background".to_owned()
        };
        let cur = self.ai_chat_notify();
        if self.store_value(K_AI_CHAT_NOTIFY, v, &cur) {
            self.emit(SettingsEvent::AiChatNotifyChanged);
        }
    }

    pub fn ai_default_partner(&self) -> String {
        self.raw_string(K_AI_DEFAULT_PARTNER).trim().to_owned()
    }

    pub fn set_ai_default_partner(&mut self, partner: &str) {
        let v = partner.trim().to_owned();
        let cur = self.ai_default_partner();
        if self.store_value(K_AI_DEFAULT_PARTNER, v, &cur) {
            self.emit(SettingsEvent::AiDefaultPartnerChanged);
        }
    }

    pub fn ai_agent_notify(&self) -> bool {
        self.raw_bool(K_AI_AGENT_NOTIFY, true)
    }

    pub fn set_ai_agent_notify(&mut self, on: bool) {
        let cur = self.ai_agent_notify();
        if self.store_value(K_AI_AGENT_NOTIFY, on, &cur) {
            self.emit(SettingsEvent::AiAgentNotifyChanged);
        }
    }

    pub fn ai_question_alarm(&self) -> bool {
        self.raw_bool(K_AI_QUESTION_ALARM, false)
    }

    pub fn set_ai_question_alarm(&mut self, on: bool) {
        let cur = self.ai_question_alarm();
        if self.store_value(K_AI_QUESTION_ALARM, on, &cur) {
            self.emit(SettingsEvent::AiQuestionAlarmChanged);
        }
    }

    pub fn app_mode(&self) -> String {
        if self.raw_string(K_APP_MODE) == "code" {
            "code".to_owned()
        } else {
            "notes".to_owned()
        }
    }

    pub fn set_app_mode(&mut self, mode: &str) {
        let v = if mode == "code" { "code" } else { "notes" }.to_owned();
        let cur = self.app_mode();
        if self.store_value(K_APP_MODE, v, &cur) {
            self.emit(SettingsEvent::AppModeChanged);
        }
    }

    pub fn extensions_notify(&self) -> bool {
        self.raw_bool(K_EXTENSIONS_NOTIFY, true)
    }

    pub fn set_extensions_notify(&mut self, on: bool) {
        let cur = self.extensions_notify();
        if self.store_value(K_EXTENSIONS_NOTIFY, on, &cur) {
            self.emit(SettingsEvent::ExtensionsNotifyChanged);
        }
    }

    pub fn ai_chat_auto_archive(&self) -> String {
        day_choice(&self.raw_string(K_AI_CHAT_AUTO_ARCHIVE))
    }

    pub fn set_ai_chat_auto_archive(&mut self, days: &str) {
        let v = day_choice(days);
        let cur = self.ai_chat_auto_archive();
        if self.store_value(K_AI_CHAT_AUTO_ARCHIVE, v, &cur) {
            self.emit(SettingsEvent::AiChatAutoArchiveChanged);
        }
    }

    pub fn ai_chat_auto_archive_days(&self) -> i32 {
        days_of(&self.ai_chat_auto_archive())
    }

    pub fn code_auto_settle(&self) -> String {
        day_choice(&self.raw_string_or(K_CODE_AUTO_SETTLE, "7"))
    }

    pub fn set_code_auto_settle(&mut self, days: &str) {
        let v = day_choice(days);
        let cur = self.code_auto_settle();
        if self.store_value(K_CODE_AUTO_SETTLE, v, &cur) {
            self.emit(SettingsEvent::CodeAutoSettleChanged);
        }
    }

    pub fn code_auto_settle_days(&self) -> i32 {
        days_of(&self.code_auto_settle())
    }

    pub fn code_worktree_cleanup(&self) -> String {
        let when = self.raw_string(K_CODE_WORKTREE_CLEANUP);
        if when == "merged" {
            when
        } else {
            day_choice(&when)
        }
    }

    pub fn set_code_worktree_cleanup(&mut self, when: &str) {
        let v = if when == "merged" {
            "merged".to_owned()
        } else {
            day_choice(when)
        };
        let cur = self.code_worktree_cleanup();
        if self.store_value(K_CODE_WORKTREE_CLEANUP, v, &cur) {
            self.emit(SettingsEvent::CodeWorktreeCleanupChanged);
        }
    }

    pub fn code_worktree_idle(&self) -> String {
        let days = self.raw_string(K_CODE_WORKTREE_IDLE);
        if days == "30" || days == "90" {
            days
        } else {
            "never".to_owned()
        }
    }

    pub fn set_code_worktree_idle(&mut self, days: &str) {
        let v = if days == "30" || days == "90" {
            days.to_owned()
        } else {
            "never".to_owned()
        };
        let cur = self.code_worktree_idle();
        if self.store_value(K_CODE_WORKTREE_IDLE, v, &cur) {
            self.emit(SettingsEvent::CodeWorktreeIdleChanged);
        }
    }

    pub fn code_worktree_idle_days(&self) -> i32 {
        days_of(&self.code_worktree_idle())
    }

    pub fn chat_tool_calls(&self) -> String {
        one_of(&self.raw_string(K_CHAT_TOOL_CALLS), CHAT_TOOL_CALLS_CHOICES)
    }

    pub fn set_chat_tool_calls(&mut self, shown: &str) {
        let v = one_of(shown, CHAT_TOOL_CALLS_CHOICES);
        let cur = self.chat_tool_calls();
        if self.store_value(K_CHAT_TOOL_CALLS, v, &cur) {
            self.emit(SettingsEvent::ChatToolCallsChanged);
        }
    }

    pub fn flashcards_enabled(&self) -> bool {
        self.raw_bool(K_FLASHCARDS, true)
    }

    pub fn set_flashcards_enabled(&mut self, on: bool) {
        let cur = self.flashcards_enabled();
        if self.store_value(K_FLASHCARDS, on, &cur) {
            self.emit(SettingsEvent::FlashcardsEnabledChanged);
        }
    }

    pub fn flashcards_new_per_day(&self) -> i32 {
        self.store
            .get(K_FLASHCARDS_NEW)
            .and_then(|v| v.to_i32())
            .map_or(20, |n| n.clamp(0, 9999))
    }

    pub fn set_flashcards_new_per_day(&mut self, n: i32) {
        let v = n.clamp(0, 9999);
        let cur = self.flashcards_new_per_day();
        if self.store_value(K_FLASHCARDS_NEW, v, &cur) {
            self.emit(SettingsEvent::FlashcardsSettingsChanged);
        }
    }

    pub fn flashcards_retention(&self) -> i32 {
        self.store
            .get(K_FLASHCARDS_RETENTION)
            .and_then(|v| v.to_i32())
            .map_or(90, |n| n.clamp(70, 99))
    }

    pub fn set_flashcards_retention(&mut self, percent: i32) {
        let v = percent.clamp(70, 99);
        let cur = self.flashcards_retention();
        if self.store_value(K_FLASHCARDS_RETENTION, v, &cur) {
            self.emit(SettingsEvent::FlashcardsSettingsChanged);
        }
    }

    pub fn flashcards_type_answer(&self) -> bool {
        self.raw_bool(K_FLASHCARDS_TYPE_ANSWER, false)
    }

    pub fn set_flashcards_type_answer(&mut self, on: bool) {
        let cur = self.flashcards_type_answer();
        if self.store_value(K_FLASHCARDS_TYPE_ANSWER, on, &cur) {
            self.emit(SettingsEvent::FlashcardsSettingsChanged);
        }
    }

    pub fn flashcards_tags(&self) -> String {
        let tags = simplified(&self.raw_string(K_FLASHCARDS_TAGS));
        if tags.is_empty() {
            "flashcards, fiszki".to_owned()
        } else {
            tags
        }
    }

    pub fn set_flashcards_tags(&mut self, tags: &str) {
        let mut clean = simplified(tags);
        if clean.is_empty() {
            clean = "flashcards, fiszki".to_owned();
        }
        let cur = self.flashcards_tags();
        if self.store_value(K_FLASHCARDS_TAGS, clean, &cur) {
            self.emit(SettingsEvent::FlashcardsSettingsChanged);
        }
    }

    pub fn flashcards_settings(&self) -> FlashcardsSettings {
        FlashcardsSettings {
            tags: self.flashcards_tags(),
            new_per_day: self.flashcards_new_per_day(),
            retention: f64::from(self.flashcards_retention()) / 100.0,
            type_answer: self.flashcards_type_answer(),
        }
    }

    pub fn enabled_extensions(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.gym_enabled() {
            out.push("silownia".to_owned());
        }
        if self.habits_enabled() {
            out.push("nawyki".to_owned());
        }
        if self.assistant_enabled() {
            out.push("asystent".to_owned());
        }
        if self.flashcards_enabled() {
            out.push("fiszki".to_owned());
        }
        out
    }

    pub fn ai_provider(&self) -> String {
        let p = self.raw_string_or(K_AI_PROVIDER, "anthropic");
        if p == "openai" || p == "local" {
            p
        } else {
            "anthropic".to_owned()
        }
    }

    pub fn set_ai_provider(&mut self, provider: &str) {
        let p = if provider == "openai" || provider == "local" {
            provider.to_owned()
        } else {
            "anthropic".to_owned()
        };
        let cur = self.ai_provider();
        if self.store_value(K_AI_PROVIDER, p, &cur) {
            self.emit(SettingsEvent::AiChanged);
        }
    }

    pub fn ai_local_model(&self) -> String {
        let id = self.raw_string(K_AI_LOCAL_MODEL);
        if brulion_ai::local_model(&id).is_some() || brulion_ai::ownmodels::is_own_model_id(&id) {
            id
        } else {
            String::new()
        }
    }

    pub fn set_ai_local_model(&mut self, id: &str) {
        let v = if brulion_ai::local_model(id).is_some()
            || brulion_ai::ownmodels::is_own_model_id(id)
        {
            id.to_owned()
        } else {
            String::new()
        };
        let cur = self.ai_local_model();
        if self.store_value(K_AI_LOCAL_MODEL, v, &cur) {
            self.emit(SettingsEvent::AiChanged);
        }
    }

    pub fn ai_model(&self) -> String {
        self.raw_string(K_AI_MODEL)
    }

    pub fn set_ai_model(&mut self, model: &str) {
        let v = left(model.trim(), 200).to_owned();
        let cur = self.ai_model();
        if self.store_value(K_AI_MODEL, v, &cur) {
            self.emit(SettingsEvent::AiChanged);
        }
    }

    pub fn ai_base_url(&self) -> String {
        self.raw_string(K_AI_BASE_URL)
    }

    pub fn set_ai_base_url(&mut self, url: &str) {
        let v = left(url.trim(), 500).to_owned();
        let cur = self.ai_base_url();
        if self.store_value(K_AI_BASE_URL, v, &cur) {
            self.emit(SettingsEvent::AiChanged);
        }
    }

    pub fn ai_unencrypted(&self) -> bool {
        let settings = brulion_ai::Settings {
            provider: self.ai_provider(),
            base_url: self.ai_base_url(),
            ..brulion_ai::Settings::default()
        };
        settings.unencrypted()
    }

    fn ai_key_file(&self) -> String {
        format!("{}/secrets/ai-key", self.secrets.data_dir())
    }

    pub fn has_ai_key(&self) -> bool {
        self.secrets.has_non_empty(&self.ai_key_file())
    }

    pub fn set_ai_key(&mut self, key: &str) -> bool {
        let had = self.has_ai_key();
        let trimmed = key.trim();
        self.ai_key_secret
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .reset(trimmed);
        let path = self.ai_key_file();
        let ok = self.secrets.write(&path, trimmed);
        if if trimmed.is_empty() { had } else { ok } {
            self.emit(SettingsEvent::AiChanged);
        }
        ok
    }

    pub fn ai_key(&self) -> String {
        let key = self.secrets.read_trimmed(&self.ai_key_file());
        self.ai_key_secret
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .reset(&key);
        key
    }

    // ---- AI agents (ACP) ------------------------------------------------------------------------

    fn acp_token_file(&self, id: &str) -> String {
        format!("{}/secrets/acp-{id}", self.secrets.data_dir())
    }

    pub fn acp_available(&self) -> bool {
        self.env.acp_available() || self.env.acp_remote_available()
    }

    pub fn acp_programs_available(&self) -> bool {
        self.env.acp_available()
    }

    fn agent_runs(&self, agent: &AgentConfig) -> bool {
        if agent.is_remote() {
            self.env.acp_remote_available()
        } else {
            self.env.acp_available()
        }
    }

    pub fn acp_agents(&self) -> Vec<AgentConfig> {
        let mut out: Vec<AgentConfig> = Vec::new();
        if !self.acp_available() {
            return out;
        }
        let raw = self.raw_string(K_ACP_AGENTS);
        let Ok(JsonValue::Array(rows)) = parse_json(raw.as_bytes()) else {
            return out;
        };
        for v in rows {
            let Some(o) = v.as_object() else {
                continue;
            };
            let mut a = AgentConfig {
                id: o.value("id").to_qstring(),
                name: left(&simplified(&o.value("name").to_qstring()), 80).to_owned(),
                command: left(o.value("command").to_qstring().trim(), 2000).to_owned(),
                tools: o.value("tools").to_bool_or(true),
                options: o.value("options").as_object().cloned().unwrap_or_default(),
                known: o.value("known").as_array().cloned().unwrap_or_default(),
                app_access: o.value("app").to_bool_or(false),
                ..AgentConfig::default()
            };
            let url = left(o.value("url").to_qstring().trim(), 500).to_owned();
            if !url.is_empty() {
                let parsed = Url::parse(&url, ParsingMode::Strict);
                if !parsed.is_valid()
                    || (parsed.scheme() != "https" && parsed.scheme() != "http")
                    || parsed.host().is_empty()
                {
                    continue;
                }
                a.url = url;
                a.remote = left(o.value("remote").to_qstring().trim(), 40).to_owned();
                a.host = left(&simplified(&o.value("host").to_qstring()), 80).to_owned();
                a.root = left(&o.value("root").to_qstring(), 1000).to_owned();
                if a.remote.is_empty() {
                    continue;
                }
                if a.host.is_empty() {
                    a.host = parsed.host();
                }
                a.token = self.secrets.read_trimmed(&self.acp_token_file(&a.id));
                if !a.token.is_empty() {
                    add_secret(&a.token);
                }
            }
            if !valid_agent_id(&a.id) || out.iter().any(|b| b.id == a.id) {
                continue;
            }
            if !self.agent_runs(&a) {
                continue;
            }
            if a.name.is_empty() {
                a.name = a.id.clone();
            }
            out.push(a);
            if out.len() == MAX_ACP_AGENTS {
                break;
            }
        }
        out
    }

    pub fn acp_agent_rows(&self) -> Vec<AgentRow> {
        let mut rows = Vec::new();
        for a in self.acp_agents() {
            let command = if utf16_len(&a.command) > 56 {
                format!("{}…{}", left(&a.command, 24), right_utf16(&a.command, 31))
            } else {
                a.command.clone()
            };
            let tools = if a.tools {
                tr!("brulion::shell::AppSettings", "with Brulion's tools")
            } else {
                tr!("brulion::shell::AppSettings", "without Brulion's tools")
            };
            let mut summary = if command.is_empty() {
                tr!(
                    "brulion::shell::AppSettings",
                    "No command yet: Edit… sets it."
                )
            } else {
                format!("{command} · {tools}")
            };
            if !command.is_empty() && a.tools && a.app_access {
                summary.push_str(" · ");
                summary.push_str(&tr!("brulion::shell::AppSettings", "may change the app"));
            }
            if a.is_remote() {
                summary = if a.token.is_empty() {
                    tr!(
                        "brulion::shell::AppSettings",
                        "On %1 — not paired: remove it and pair again",
                        a.host
                    )
                } else {
                    let mut s = tr!(
                        "brulion::shell::AppSettings",
                        "On %1 (%2) · %3",
                        a.host,
                        a.url,
                        tools
                    );
                    if a.tools && a.app_access {
                        s.push_str(" · ");
                        s.push_str(&tr!("brulion::shell::AppSettings", "may change the app"));
                    }
                    s
                };
            }
            let remote = a.is_remote();
            rows.push(AgentRow {
                id: a.id,
                name: a.name,
                command: a.command,
                tools: a.tools,
                app: a.app_access,
                remote,
                host: a.host,
                summary,
            });
        }
        rows
    }

    fn store_acp_agents(&mut self, agents: &[AgentConfig]) {
        let value = to_json(
            &JsonValue::Array(agent_rows_json(agents)),
            JsonFormat::Compact,
        );
        let cur = self.raw_string(K_ACP_AGENTS);
        if self.store_value(K_ACP_AGENTS, value, &cur) {
            self.emit(SettingsEvent::AcpAgentsChanged);
        }
    }

    pub fn add_remote_acp_agents(&mut self, paired: &[AgentConfig]) -> Vec<String> {
        let mut agents = self.acp_agents();
        let mut ids = Vec::new();
        for r in paired {
            if !r.is_remote() || r.remote.is_empty() {
                continue;
            }
            let idx = if let Some(pos) = agents
                .iter()
                .position(|a| a.url == r.url && a.remote == r.remote)
            {
                pos
            } else {
                if agents.len() >= MAX_ACP_AGENTS {
                    break;
                }
                let host = id_part(&r.host);
                let remote_part = id_part(&r.remote);
                let base = if host.is_empty() {
                    remote_part
                } else {
                    format!("{host}-{remote_part}")
                };
                let mut name = left(&simplified(&r.name), 80).to_owned();
                if name.is_empty() {
                    name = r.remote.clone();
                }
                let fresh = AgentConfig {
                    id: free_agent_id(if base.is_empty() { "agent" } else { &base }, &agents),
                    name,
                    ..AgentConfig::default()
                };
                agents.push(fresh);
                agents.len() - 1
            };
            let a = &mut agents[idx];
            a.command = left(r.command.trim(), 2000).to_owned();
            a.tools = r.tools;
            a.url = r.url.clone();
            a.remote = r.remote.clone();
            a.host = left(&simplified(&r.host), 80).to_owned();
            a.root = r.root.clone();
            a.token = r.token.clone();
            let agent_id = a.id.clone();
            let token_path = self.acp_token_file(&agent_id);
            if !self.secrets.write(&token_path, &r.token) {
                log::warn!(
                    target: "brulion.app",
                    "AI agents: the token for {agent_id} could not be kept"
                );
            }
            add_secret(&r.token);
            ids.push(agent_id);
        }
        if !ids.is_empty() {
            self.store_acp_agents(&agents);
        }
        ids
    }

    pub fn add_acp_agent(&mut self, preset: &str) -> String {
        let mut agents = self.acp_agents();
        if !self.acp_programs_available() || agents.len() >= MAX_ACP_AGENTS {
            return String::new();
        }
        let mut a = default_presets()
            .into_iter()
            .find(|p| p.id == preset)
            .unwrap_or_else(|| AgentConfig {
                id: "agent".to_owned(),
                name: tr!("brulion::shell::AppSettings", "My agent"),
                ..AgentConfig::default()
            });
        a.id = free_agent_id(&a.id, &agents);
        let id = a.id.clone();
        agents.push(a);
        self.store_acp_agents(&agents);
        id
    }

    pub fn set_acp_agent_name(&mut self, id: &str, name: &str) {
        let mut agents = self.acp_agents();
        let clean = simplified(name);
        for a in &mut agents {
            if a.id == id && !clean.is_empty() {
                a.name = left(&clean, 80).to_owned();
            }
        }
        self.store_acp_agents(&agents);
    }

    pub fn set_acp_agent_command(&mut self, id: &str, command: &str) {
        let mut agents = self.acp_agents();
        for a in &mut agents {
            if a.id == id {
                a.command = left(command.trim(), 2000).to_owned();
            }
        }
        self.store_acp_agents(&agents);
    }

    pub fn set_acp_agent_tools(&mut self, id: &str, on: bool) {
        let mut agents = self.acp_agents();
        for a in &mut agents {
            if a.id == id {
                a.tools = on;
            }
        }
        self.store_acp_agents(&agents);
    }

    pub fn set_acp_agent_app(&mut self, id: &str, on: bool) {
        let mut agents = self.acp_agents();
        for a in &mut agents {
            if a.id == id {
                a.app_access = on;
            }
        }
        self.store_acp_agents(&agents);
    }

    pub fn set_acp_agent_memory(&mut self, id: &str, options: JsonObject, known: Vec<JsonValue>) {
        let mut agents = self.acp_agents();
        for a in &mut agents {
            if a.id == id {
                a.options = options.clone();
                a.known = known.clone();
            }
        }
        self.store_acp_agents(&agents);
    }

    pub fn remove_acp_agent(&mut self, id: &str) {
        let mut agents = self.acp_agents();
        agents.retain(|a| a.id != id);
        if valid_agent_id(id) {
            let path = self.acp_token_file(id);
            let _ = self.secrets.write(&path, "");
        }
        self.store_acp_agents(&agents);
    }

    pub fn acp_presets(&self) -> Vec<AgentPreset> {
        if !self.acp_programs_available() {
            return Vec::new();
        }
        default_presets()
            .into_iter()
            .map(|p| AgentPreset {
                id: p.id,
                name: p.name,
                command: p.command,
            })
            .collect()
    }

    // ---- Remote MCP server ----------------------------------------------------------------------

    pub fn mcp_server_enabled(&self) -> bool {
        self.raw_bool(K_MCP_SERVER_ENABLED, false)
    }

    pub fn set_mcp_server_enabled(&mut self, on: bool) {
        let cur = self.mcp_server_enabled();
        if self.store_value(K_MCP_SERVER_ENABLED, on, &cur) {
            self.emit(SettingsEvent::McpServerChanged);
        }
    }

    pub fn mcp_server_port(&self) -> i32 {
        self.store
            .get(K_MCP_SERVER_PORT)
            .and_then(|v| v.to_i32())
            .filter(|p| (1024..=65535).contains(p))
            .unwrap_or(8780)
    }

    pub fn set_mcp_server_port(&mut self, port: i32) {
        if !(1024..=65535).contains(&port) {
            return;
        }
        let cur = self.mcp_server_port();
        if self.store_value(K_MCP_SERVER_PORT, port, &cur) {
            self.emit(SettingsEvent::McpServerChanged);
        }
    }

    pub fn mcp_server_public_url(&self) -> String {
        self.raw_string(K_MCP_SERVER_PUBLIC_URL)
    }

    pub fn set_mcp_server_public_url(&mut self, url: &str) {
        let clean = left(url.trim(), 500).trim_end_matches('/').to_owned();
        let cur = self.mcp_server_public_url();
        if self.store_value(K_MCP_SERVER_PUBLIC_URL, clean, &cur) {
            self.emit(SettingsEvent::McpServerChanged);
        }
    }

    pub fn mcp_server_read_only(&self) -> bool {
        self.raw_bool(K_MCP_SERVER_READ_ONLY, false)
    }

    pub fn set_mcp_server_read_only(&mut self, on: bool) {
        let cur = self.mcp_server_read_only();
        if self.store_value(K_MCP_SERVER_READ_ONLY, on, &cur) {
            self.emit(SettingsEvent::McpServerChanged);
        }
    }

    pub fn mcp_server_password_file(&self) -> String {
        format!("{}/secrets/mcp-password", self.secrets.data_dir())
    }

    pub fn has_mcp_server_password(&self) -> bool {
        self.secrets.has_non_empty(&self.mcp_server_password_file())
    }

    pub fn set_mcp_server_password(&mut self, password: &str) -> bool {
        let len = utf16_len(password);
        if !password.is_empty() && !(8..=1024).contains(&len) {
            return false;
        }
        let had = self.has_mcp_server_password();
        self.mcp_password_secret
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .reset(password);
        let path = self.mcp_server_password_file();
        let ok = self.secrets.write(&path, password);
        if ok || had != self.has_mcp_server_password() {
            self.emit(SettingsEvent::McpServerChanged);
        }
        ok
    }

    // ---- Look & Reset ---------------------------------------------------------------------------

    pub fn rail_expands(&self) -> bool {
        self.raw_bool(K_RAIL_EXPANDS, true)
    }

    pub fn set_rail_expands(&mut self, on: bool) {
        let cur = self.rail_expands();
        if self.store_value(K_RAIL_EXPANDS, on, &cur) {
            self.emit(SettingsEvent::RailExpandsChanged);
        }
    }

    pub fn new_look(&self) -> bool {
        self.raw_bool(K_NEW_LOOK, false)
    }

    pub fn set_new_look(&mut self, on: bool) {
        let font = self.editor_font();
        let cur = self.new_look();
        if !self.store_value(K_NEW_LOOK, on, &cur) {
            return;
        }
        self.emit(SettingsEvent::NewLookChanged);
        if self.editor_font() != font {
            self.emit(SettingsEvent::EditorFontChanged);
        }
    }

    pub fn outline_style(&self) -> String {
        one_of(&self.raw_string(K_OUTLINE_STYLE), OUTLINE_STYLE_CHOICES)
    }

    pub fn set_outline_style(&mut self, style: &str) {
        let v = one_of(style, OUTLINE_STYLE_CHOICES);
        let cur = self.outline_style();
        if self.store_value(K_OUTLINE_STYLE, v, &cur) {
            self.emit(SettingsEvent::OutlineStyleChanged);
        }
    }

    pub fn reset_appearance(&mut self) {
        self.set_accent_color("coral");
        self.set_light_surface("paper");
        self.set_dark_surface("graphite");
        self.set_ui_font_family("");
        self.set_density("comfortable");
        self.set_font_scale(1.0);
        self.set_interface_scale(0.0);
        if self.store.contains(K_EDITOR_FONT) {
            self.store.remove(K_EDITOR_FONT);
            self.emit(SettingsEvent::EditorFontChanged);
        }
        self.set_outline_style("dots");
        self.set_editor_font_family("");
        self.set_editor_mono_family("");
        self.set_editor_font_size(16);
        self.set_editor_line_spacing("normal");
    }

    // ---- Editor ---------------------------------------------------------------------------------

    pub fn editor_font(&self) -> String {
        let fallback = if self.new_look() { "serif" } else { "sans" };
        one_of(
            &self.raw_string_or(K_EDITOR_FONT, fallback),
            EDITOR_FONT_CHOICES,
        )
    }

    pub fn set_editor_font(&mut self, font: &str) {
        let v = one_of(font, EDITOR_FONT_CHOICES);
        let cur = self.editor_font();
        if self.store_value(K_EDITOR_FONT, v, &cur) {
            self.emit(SettingsEvent::EditorFontChanged);
        }
    }

    pub fn editor_font_family(&self) -> String {
        Self::clean_font_family(&self.raw_string(K_EDITOR_FONT_FAMILY))
    }

    pub fn set_editor_font_family(&mut self, family: &str) {
        let v = Self::clean_font_family(family);
        let cur = self.editor_font_family();
        if self.store_value(K_EDITOR_FONT_FAMILY, v, &cur) {
            self.emit(SettingsEvent::FontFamiliesChanged);
        }
    }

    pub fn editor_mono_family(&self) -> String {
        Self::clean_font_family(&self.raw_string(K_EDITOR_MONO_FAMILY))
    }

    pub fn set_editor_mono_family(&mut self, family: &str) {
        let v = Self::clean_font_family(family);
        let cur = self.editor_mono_family();
        if self.store_value(K_EDITOR_MONO_FAMILY, v, &cur) {
            self.emit(SettingsEvent::FontFamiliesChanged);
        }
    }

    pub fn editor_line_spacing(&self) -> String {
        one_of(
            &self.raw_string(K_EDITOR_LINE_SPACING),
            LINE_SPACING_CHOICES,
        )
    }

    pub fn set_editor_line_spacing(&mut self, spacing: &str) {
        let v = one_of(spacing, LINE_SPACING_CHOICES);
        let cur = self.editor_line_spacing();
        if self.store_value(K_EDITOR_LINE_SPACING, v, &cur) {
            self.emit(SettingsEvent::EditorLineSpacingChanged);
        }
    }

    pub fn editor_font_size(&self) -> i32 {
        self.store
            .get(K_EDITOR_FONT_SIZE)
            .and_then(|v| v.to_i32())
            .map_or(16, |px| px.clamp(12, 28))
    }

    pub fn set_editor_font_size(&mut self, px: i32) {
        let v = px.clamp(12, 28);
        let cur = self.editor_font_size();
        if self.store_value(K_EDITOR_FONT_SIZE, v, &cur) {
            self.emit(SettingsEvent::EditorFontSizeChanged);
        }
    }

    pub fn editor_width(&self) -> i32 {
        let Some(px) = self.store.get(K_EDITOR_WIDTH).and_then(|v| v.to_i32()) else {
            return 680;
        };
        if px == 760 {
            return 680;
        }
        if px == 640 {
            return 600;
        }
        if px <= 0 { 0 } else { px.clamp(480, 1600) }
    }

    pub fn set_editor_width(&mut self, px: i32) {
        let v = if px <= 0 { 0 } else { px.clamp(480, 1600) };
        let cur = self.editor_width();
        if self.store_value(K_EDITOR_WIDTH, v, &cur) {
            self.emit(SettingsEvent::EditorWidthChanged);
        }
    }

    pub fn editor_source_mode(&self) -> bool {
        self.raw_bool(K_EDITOR_SOURCE, false)
    }

    pub fn set_editor_source_mode(&mut self, on: bool) {
        let cur = self.editor_source_mode();
        if self.store_value(K_EDITOR_SOURCE, on, &cur) {
            self.emit(SettingsEvent::EditorSourceModeChanged);
        }
    }

    pub fn properties_expanded(&self) -> bool {
        self.raw_bool(K_PROPERTIES_EXPANDED, false)
    }

    pub fn set_properties_expanded(&mut self, on: bool) {
        let cur = self.properties_expanded();
        if self.store_value(K_PROPERTIES_EXPANDED, on, &cur) {
            self.emit(SettingsEvent::PropertiesExpandedChanged);
        }
    }

    pub fn web_pictures_shown(&self) -> bool {
        self.raw_bool(K_WEB_PICTURES, false)
    }

    pub fn set_web_pictures_shown(&mut self, on: bool) {
        let cur = self.web_pictures_shown();
        if self.store_value(K_WEB_PICTURES, on, &cur) {
            self.emit(SettingsEvent::WebPicturesShownChanged);
        }
    }

    pub fn picture_frames(&self) -> bool {
        self.raw_bool(K_PICTURE_FRAMES, false)
    }

    pub fn set_picture_frames(&mut self, on: bool) {
        let cur = self.picture_frames();
        if self.store_value(K_PICTURE_FRAMES, on, &cur) {
            self.emit(SettingsEvent::PictureFramesChanged);
        }
    }

    pub fn light_picture_backing(&self) -> bool {
        self.raw_bool(K_LIGHT_PICTURE_BACKING, true)
    }

    pub fn set_light_picture_backing(&mut self, on: bool) {
        let cur = self.light_picture_backing();
        if self.store_value(K_LIGHT_PICTURE_BACKING, on, &cur) {
            self.emit(SettingsEvent::LightPictureBackingChanged);
        }
    }

    pub fn code_line_numbers(&self) -> bool {
        self.raw_bool(K_CODE_LINE_NUMBERS, false)
    }

    pub fn set_code_line_numbers(&mut self, on: bool) {
        let cur = self.code_line_numbers();
        if self.store_value(K_CODE_LINE_NUMBERS, on, &cur) {
            self.emit(SettingsEvent::CodeLineNumbersChanged);
        }
    }

    pub fn atrament_paused() -> bool {
        true
    }

    pub fn terminal_atrament(&self) -> bool {
        !Self::atrament_paused() && self.raw_bool(K_TERMINAL_ATRAMENT, false)
    }

    pub fn set_terminal_atrament(&mut self, on: bool) {
        if Self::atrament_paused() {
            return;
        }
        let cur = self.terminal_atrament();
        if self.store_value(K_TERMINAL_ATRAMENT, on, &cur) {
            self.emit(SettingsEvent::TerminalAtramentChanged);
        }
    }

    pub fn editor_atrament(&self) -> bool {
        !Self::atrament_paused() && self.raw_bool(K_EDITOR_ATRAMENT, false)
    }

    pub fn set_editor_atrament(&mut self, on: bool) {
        if Self::atrament_paused() {
            return;
        }
        let cur = self.editor_atrament();
        if self.store_value(K_EDITOR_ATRAMENT, on, &cur) {
            self.emit(SettingsEvent::EditorAtramentChanged);
        }
    }

    pub fn views_atrament(&self) -> bool {
        !Self::atrament_paused()
            && self.raw_bool(
                K_VIEWS_ATRAMENT,
                !self.env.has_env("BRULION_TEST_QML_VIEWS"),
            )
    }

    pub fn set_views_atrament(&mut self, on: bool) {
        if Self::atrament_paused() {
            return;
        }
        let cur = self.views_atrament();
        if self.store_value(K_VIEWS_ATRAMENT, on, &cur) {
            self.emit(SettingsEvent::ViewsAtramentChanged);
        }
    }

    pub fn spell_check(&self) -> bool {
        self.raw_bool(K_SPELL_CHECK, true)
    }

    pub fn set_spell_check(&mut self, on: bool) {
        let cur = self.spell_check();
        if self.store_value(K_SPELL_CHECK, on, &cur) {
            self.emit(SettingsEvent::SpellCheckChanged);
        }
    }

    pub fn attachment_search(&self) -> bool {
        self.raw_bool(K_ATTACHMENT_SEARCH, true)
    }

    pub fn set_attachment_search(&mut self, on: bool) {
        let cur = self.attachment_search();
        if self.store_value(K_ATTACHMENT_SEARCH, on, &cur) {
            self.emit(SettingsEvent::AttachmentSearchChanged);
        }
    }

    pub fn attachment_ocr(&self) -> bool {
        self.raw_bool(K_ATTACHMENT_OCR, false)
    }

    pub fn set_attachment_ocr(&mut self, on: bool) {
        let cur = self.attachment_ocr();
        if self.store_value(K_ATTACHMENT_OCR, on, &cur) {
            self.emit(SettingsEvent::AttachmentSearchChanged);
        }
    }

    pub fn attachment_ocr_languages(&self) -> String {
        let v = self.raw_string(K_ATTACHMENT_OCR_LANGUAGES);
        let trimmed = v.trim();
        if trimmed.is_empty() {
            "auto".to_owned()
        } else {
            trimmed.to_owned()
        }
    }

    pub fn set_attachment_ocr_languages(&mut self, languages: &str) {
        let trimmed = languages.trim();
        let v = if trimmed.is_empty() {
            "auto".to_owned()
        } else {
            left(trimmed, 200).to_owned()
        };
        let cur = self.attachment_ocr_languages();
        if self.store_value(K_ATTACHMENT_OCR_LANGUAGES, v, &cur) {
            self.emit(SettingsEvent::AttachmentSearchChanged);
        }
    }

    pub fn task_status_history(&self) -> bool {
        self.raw_bool(K_TASK_STATUS_HISTORY, false)
    }

    pub fn set_task_status_history(&mut self, on: bool) {
        let cur = self.task_status_history();
        if self.store_value(K_TASK_STATUS_HISTORY, on, &cur) {
            self.emit(SettingsEvent::TaskStatusHistoryChanged);
        }
    }

    pub fn spell_languages(&self) -> String {
        one_of(&self.raw_string(K_SPELL_LANGUAGES), SPELL_LANGUAGE_CHOICES)
    }

    pub fn set_spell_languages(&mut self, languages: &str) {
        let v = one_of(languages, SPELL_LANGUAGE_CHOICES);
        let cur = self.spell_languages();
        if self.store_value(K_SPELL_LANGUAGES, v, &cur) {
            self.emit(SettingsEvent::SpellLanguagesChanged);
        }
    }

    pub fn save_memory(&self) -> bool {
        self.raw_bool(K_SAVE_MEMORY, false)
    }

    pub fn set_save_memory(&mut self, on: bool) {
        let cur = self.save_memory();
        if self.store_value(K_SAVE_MEMORY, on, &cur) {
            self.emit(SettingsEvent::SaveMemoryChanged);
        }
    }

    pub fn spell_whole_page(&self) -> bool {
        self.raw_bool(K_SPELL_WHOLE_PAGE, false)
    }

    pub fn set_spell_whole_page(&mut self, on: bool) {
        let cur = self.spell_whole_page();
        if self.store_value(K_SPELL_WHOLE_PAGE, on, &cur) {
            self.emit(SettingsEvent::SpellWholePageChanged);
        }
    }

    pub fn spelling_words(&self) -> Vec<String> {
        self.raw_stored_list(K_SPELLING_WORDS)
    }

    pub fn set_spelling_words(&mut self, words: &[String]) {
        let mut clean = Vec::new();
        for w in words {
            let t = w.trim();
            if !t.is_empty()
                && utf16_len(t) <= 100
                && !t.contains('\n')
                && !clean.iter().any(|x| x == t)
            {
                clean.push(t.to_owned());
            }
        }
        let cur = self.spelling_words();
        if self.store_value(K_SPELLING_WORDS, clean, &cur) {
            self.emit(SettingsEvent::SpellingWordsChanged);
        }
    }

    pub fn recent_commands(&self) -> Vec<String> {
        let mut out = Vec::new();
        for cmd in self.raw_stored_list(K_RECENT_COMMANDS) {
            if !cmd.is_empty() && !out.contains(&cmd) {
                out.push(cmd);
                if out.len() == RECENT_COMMANDS_KEPT {
                    break;
                }
            }
        }
        out
    }

    pub fn note_command_used(&mut self, id: &str) {
        let clean = id.trim();
        if clean.is_empty() || utf16_len(clean) > 200 {
            return;
        }
        let mut list = self.recent_commands();
        list.retain(|x| x != clean);
        list.insert(0, clean.to_owned());
        list.truncate(RECENT_COMMANDS_KEPT);
        let cur = self.recent_commands();
        if self.store_value(K_RECENT_COMMANDS, list, &cur) {
            self.emit(SettingsEvent::RecentCommandsChanged);
        }
    }

    pub fn export_web_pictures(&self) -> String {
        one_of(
            &self.raw_string(K_EXPORT_WEB_PICTURES),
            WEB_PICTURE_EXPORT_CHOICES,
        )
    }

    pub fn set_export_web_pictures(&mut self, mode: &str) {
        let v = one_of(mode, WEB_PICTURE_EXPORT_CHOICES);
        let cur = self.export_web_pictures();
        if self.store_value(K_EXPORT_WEB_PICTURES, v, &cur) {
            self.emit(SettingsEvent::ExportWebPicturesChanged);
        }
    }

    pub fn word_count_shown(&self) -> bool {
        self.value_bool(K_WORD_COUNT, true)
    }

    pub fn set_word_count_shown(&mut self, on: bool) {
        let cur = self.word_count_shown();
        if self.store_value(K_WORD_COUNT, on, &cur) {
            self.emit(SettingsEvent::WordCountShownChanged);
        }
    }

    pub fn focus_mode(&self) -> bool {
        self.value_bool(K_FOCUS_MODE, false)
    }

    pub fn set_focus_mode(&mut self, on: bool) {
        let cur = self.focus_mode();
        if self.store_value(K_FOCUS_MODE, on, &cur) {
            self.emit(SettingsEvent::FocusModeChanged);
        }
    }

    pub fn reading_mode(&self) -> bool {
        self.value_bool(K_READING_MODE, false)
    }

    pub fn set_reading_mode(&mut self, on: bool) {
        let cur = self.reading_mode();
        if self.store_value(K_READING_MODE, on, &cur) {
            self.emit(SettingsEvent::ReadingModeChanged);
        }
    }

    pub fn typewriter_scrolling(&self) -> bool {
        self.value_bool(K_TYPEWRITER, false)
    }

    pub fn set_typewriter_scrolling(&mut self, on: bool) {
        let cur = self.typewriter_scrolling();
        if self.store_value(K_TYPEWRITER, on, &cur) {
            self.emit(SettingsEvent::TypewriterScrollingChanged);
        }
    }

    pub fn vim_mode(&self) -> bool {
        self.value_bool(K_VIM_MODE, false)
    }

    pub fn set_vim_mode(&mut self, on: bool) {
        let cur = self.vim_mode();
        if self.store_value(K_VIM_MODE, on, &cur) {
            self.emit(SettingsEvent::VimModeChanged);
        }
    }

    // ---- Keyboard shortcuts ---------------------------------------------------------------------

    pub fn shortcut_overrides(&self) -> BTreeMap<String, SettingValue> {
        let mut out = BTreeMap::new();
        for id in self.store.child_keys(K_SHORTCUTS) {
            let key = format!("{K_SHORTCUTS}/{id}");
            if let Some(v) = self.store.get(&key) {
                out.insert(id, v);
            }
        }
        out
    }

    pub fn set_shortcut_override(&mut self, id: &str, sequence: Option<&str>) {
        if id.is_empty() || id.contains('/') || id.contains('\\') {
            return;
        }
        let k = format!("{K_SHORTCUTS}/{id}");
        match sequence {
            Some(seq) => self.store.set(&k, SettingValue::String(seq.to_owned())),
            None => self.store.remove(&k),
        }
    }

    pub fn clear_shortcut_overrides(&mut self) {
        self.store.remove(K_SHORTCUTS);
    }

    // ---- Vaults ---------------------------------------------------------------------------------

    pub fn current_vault(&self) -> String {
        self.raw_string(K_CURRENT_VAULT)
    }

    pub fn set_current_vault(&mut self, path: &str) {
        self.adopt_notebook_keys(path);
        let clean = self.clean_path(path);
        let cur = self.current_vault();
        if self.store_value(K_CURRENT_VAULT, clean, &cur) {
            self.emit(SettingsEvent::CurrentVaultChanged);
            self.emit(SettingsEvent::NextcloudChanged);
            self.emit(SettingsEvent::DeviceFolderChanged);
        }
    }

    // ---- Device folder links --------------------------------------------------------------------

    pub fn device_folder_link(&self, notebook: &str) -> DeviceFolderLink {
        let id = self.notebook_id(notebook);
        if id.is_empty() {
            return DeviceFolderLink::default();
        }
        let group = format!("{K_DEVICE_FOLDERS}/{id}/");
        let address = self.raw_string(&format!("{group}address"));
        if address.is_empty() {
            return DeviceFolderLink::default();
        }
        DeviceFolderLink {
            address,
            name: self.raw_string(&format!("{group}name")),
            place: self.raw_string(&format!("{group}where")),
        }
    }

    pub fn set_device_folder_link(&mut self, notebook: &str, link: &DeviceFolderLink) {
        let id = self.notebook_id(notebook);
        if id.is_empty() || *link == self.device_folder_link(notebook) {
            return;
        }
        let group = format!("{K_DEVICE_FOLDERS}/{id}");
        if link.is_empty() {
            self.store.remove(&group);
        } else {
            self.store.set(
                &format!("{group}/address"),
                SettingValue::String(link.address.clone()),
            );
            self.store.set(
                &format!("{group}/name"),
                SettingValue::String(link.name.clone()),
            );
            self.store.set(
                &format!("{group}/where"),
                SettingValue::String(link.place.clone()),
            );
            let abs = self.absolute_path(notebook);
            self.store
                .set(&format!("{group}/path"), SettingValue::String(abs));
        }
        self.store.sync();
        self.emit(SettingsEvent::DeviceFolderChanged);
    }

    pub fn device_folder_place(where_str: &str) -> String {
        static CARD: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}:(.*)$").expect("regex"));
        if let Some(rest) = where_str.strip_prefix("primary:") {
            return tr!("brulion::shell::AppSettings", "Phone storage › %1", rest);
        }
        if let Some(caps) = CARD.captures(where_str)
            && let Some(rest) = caps.get(1)
        {
            return tr!(
                "brulion::shell::AppSettings",
                "Memory card › %1",
                rest.as_str()
            );
        }
        where_str.to_owned()
    }

    pub fn device_folder_notebook(&self, address: &str) -> String {
        if address.is_empty() {
            return String::new();
        }
        for id in self.store.child_groups(K_DEVICE_FOLDERS) {
            let addr = self.raw_string(&format!("{K_DEVICE_FOLDERS}/{id}/address"));
            if addr == address {
                return self.raw_string(&format!("{K_DEVICE_FOLDERS}/{id}/path"));
            }
        }
        String::new()
    }

    pub fn device_folder_linked(&self) -> bool {
        !self.device_folder_link(&self.current_vault()).is_empty()
    }

    pub fn device_folder_name(&self) -> String {
        self.device_folder_link(&self.current_vault()).name
    }

    pub fn device_folder_where(&self) -> String {
        Self::device_folder_place(&self.device_folder_link(&self.current_vault()).place)
    }

    // ---- Recent vaults --------------------------------------------------------------------------

    pub fn recent_vaults(&self) -> Vec<RecentVaultEntry> {
        let mut out = Vec::new();
        let Some(SettingValue::List(stored)) = self.store.get(K_RECENT_VAULTS) else {
            return out;
        };
        for item in stored {
            let Some(m) = item.as_map() else {
                continue;
            };
            let path = m
                .get("path")
                .map(SettingValue::to_qstring)
                .unwrap_or_default();
            if path.is_empty() {
                continue;
            }
            let name = m
                .get("name")
                .map(SettingValue::to_qstring)
                .unwrap_or_default();
            let last_opened = m
                .get("lastOpened")
                .map(SettingValue::to_qstring)
                .unwrap_or_default();
            out.push(make_recent_entry(path, name, last_opened));
        }
        out
    }

    pub fn add_recent_vault(&mut self, raw_path: &str, when: Option<DateTime>) {
        let path = self.clean_path(raw_path);
        if path.is_empty() {
            return;
        }
        let mut list = self.recent_vaults();
        list.retain(|e| e.path != path);
        let opened = when.unwrap_or_else(|| self.env.now_local());
        let stamp = format_iso_datetime(opened);
        list.insert(0, make_recent_entry(path.clone(), String::new(), stamp));
        list.truncate(MAX_RECENT_VAULTS);
        self.store_recent_vaults(&list);
        self.emit(SettingsEvent::RecentVaultsChanged);
        self.set_current_vault(&path);
    }

    pub fn forget_recent_vault(&mut self, raw_path: &str) {
        let target = self.clean_path(raw_path);
        let mut list = self.recent_vaults();
        let before = list.len();
        list.retain(|e| e.path != target);
        if list.len() == before {
            return;
        }
        self.store_recent_vaults(&list);
        self.emit(SettingsEvent::RecentVaultsChanged);
    }

    fn store_recent_vaults(&mut self, list: &[RecentVaultEntry]) {
        let encoded = list
            .iter()
            .map(|e| {
                let mut m = BTreeMap::new();
                m.insert("path".to_owned(), SettingValue::String(e.path.clone()));
                m.insert("name".to_owned(), SettingValue::String(e.name.clone()));
                m.insert(
                    "lastOpened".to_owned(),
                    SettingValue::String(e.last_opened.clone()),
                );
                SettingValue::Map(m)
            })
            .collect();
        self.store.set(K_RECENT_VAULTS, SettingValue::List(encoded));
    }

    pub fn follows_outside_links(&self) -> bool {
        self.raw_bool(K_FOLLOW_OUTSIDE_LINKS, false)
    }

    pub fn set_follows_outside_links(&mut self, on: bool) {
        let cur = self.follows_outside_links();
        if self.store_value(K_FOLLOW_OUTSIDE_LINKS, on, &cur) {
            self.emit(SettingsEvent::FollowsOutsideLinksChanged);
        }
    }

    pub fn check_outside_links_once(
        &mut self,
        notebook: &str,
        known_before: bool,
        outside_links: bool,
    ) {
        let id = self.notebook_id(notebook);
        if id.is_empty() || self.store.contains(K_FOLLOW_OUTSIDE_LINKS) {
            return;
        }
        let checked = format!("{K_OUTSIDE_LINKS_CHECKED}/{id}");
        if self.raw_bool(&checked, false) {
            return;
        }
        self.store.set(&checked, SettingValue::Bool(true));
        let recent_here = self
            .recent_vaults()
            .iter()
            .any(|e| self.notebook_id(&e.path) == id);
        if outside_links && (known_before || recent_here) {
            self.set_follows_outside_links(true);
        }
    }

    // ---- Application ----------------------------------------------------------------------------

    pub fn close_to_tray(&self) -> bool {
        self.raw_bool(K_CLOSE_TO_TRAY, true)
    }

    pub fn set_close_to_tray(&mut self, on: bool) {
        let cur = self.close_to_tray();
        if self.store_value(K_CLOSE_TO_TRAY, on, &cur) {
            self.emit(SettingsEvent::CloseToTrayChanged);
        }
    }

    pub fn default_tray_click() -> &'static str {
        TRAY_CLICK_CHOICES[0]
    }

    pub fn tray_click(&self) -> String {
        one_of(&self.raw_string(K_TRAY_CLICK), TRAY_CLICK_CHOICES)
    }

    pub fn set_tray_click(&mut self, action: &str) {
        let v = one_of(action, TRAY_CLICK_CHOICES);
        let cur = self.tray_click();
        if self.store_value(K_TRAY_CLICK, v, &cur) {
            self.emit(SettingsEvent::TrayClickChanged);
        }
    }

    // ---- Intro ----------------------------------------------------------------------------------

    pub fn intro_done(&self) -> bool {
        let used_before = self.store.contains(K_CURRENT_VAULT) || !self.recent_vaults().is_empty();
        self.raw_bool(K_INTRO_DONE, used_before)
    }

    pub fn set_intro_done(&mut self, done: bool) {
        let cur = self.intro_done();
        if self.store_value(K_INTRO_DONE, done, &cur) {
            self.emit(SettingsEvent::IntroDoneChanged);
        }
    }

    pub fn new_notebook_config(&self) -> BTreeMap<String, SettingValue> {
        let raw = self
            .store
            .get(K_NEW_NOTEBOOK_CONFIG)
            .and_then(|v| v.as_map().cloned())
            .unwrap_or_default();
        clean_notebook_config(&raw)
    }

    pub fn set_new_notebook_config(&mut self, config: &BTreeMap<String, SettingValue>) {
        let clean = clean_notebook_config(config);
        if clean == self.new_notebook_config() {
            return;
        }
        if clean.is_empty() {
            self.store.remove(K_NEW_NOTEBOOK_CONFIG);
        } else {
            self.store
                .set(K_NEW_NOTEBOOK_CONFIG, SettingValue::Map(clean));
        }
        self.emit(SettingsEvent::NewNotebookConfigChanged);
    }

    // ---- Reminders ------------------------------------------------------------------------------

    pub fn reminders_enabled(&self) -> bool {
        self.raw_bool(K_REMINDERS_ENABLED, true)
    }

    pub fn set_reminders_enabled(&mut self, on: bool) {
        let cur = self.reminders_enabled();
        if self.store_value(K_REMINDERS_ENABLED, on, &cur) {
            self.emit(SettingsEvent::RemindersEnabledChanged);
        }
    }

    pub fn snooze_minutes(&self) -> i32 {
        self.store
            .get(K_SNOOZE)
            .and_then(|v| v.to_i32())
            .map_or(10, |v| v.clamp(1, 120))
    }

    pub fn set_snooze_minutes(&mut self, minutes: i32) {
        let v = minutes.clamp(1, 120);
        let cur = self.snooze_minutes();
        if self.store_value(K_SNOOZE, v, &cur) {
            self.emit(SettingsEvent::SnoozeMinutesChanged);
        }
    }

    pub fn alarm_ring_minutes(&self) -> i32 {
        self.store
            .get(K_ALARM_RING)
            .and_then(|v| v.to_i32())
            .map_or(10, |v| v.clamp(1, 60))
    }

    pub fn set_alarm_ring_minutes(&mut self, minutes: i32) {
        let v = minutes.clamp(1, 60);
        let cur = self.alarm_ring_minutes();
        if self.store_value(K_ALARM_RING, v, &cur) {
            self.emit(SettingsEvent::AlarmRingMinutesChanged);
        }
    }

    pub fn notify_missed(&self) -> bool {
        self.raw_bool(K_NOTIFY_MISSED, true)
    }

    pub fn set_notify_missed(&mut self, on: bool) {
        let cur = self.notify_missed();
        if self.store_value(K_NOTIFY_MISSED, on, &cur) {
            self.emit(SettingsEvent::NotifyMissedChanged);
        }
    }

    // ---- Nextcloud ------------------------------------------------------------------------------

    fn notebook_group(&mut self, notebook: &str) -> String {
        let id = self.notebook_id(notebook);
        if !id.is_empty() {
            self.adopt_notebook_keys(notebook);
            self.record_path(&id, notebook);
        }
        id
    }

    fn store_notebook_value<T>(&mut self, notebook: &str, name: &str, value: T, current: &T) -> bool
    where
        T: PartialEq + Into<SettingValue>,
    {
        let id = self.notebook_group(notebook);
        if id.is_empty() {
            return false;
        }
        let key = group_key(&id, name);
        self.store_value(&key, value, current)
    }

    fn notebook_key(&self, notebook: &str, name: &str) -> String {
        let id = self.notebook_id(notebook);
        if id.is_empty() {
            return String::new();
        }
        let own = group_key(&id, name);
        if !self.store.contains(&own) {
            let legacy = group_key(&self.legacy_notebook_id(notebook), name);
            if self.store.contains(&legacy) {
                return legacy;
            }
        }
        own
    }

    fn has_notebook_value(&self, notebook: &str, name: &str) -> bool {
        let k = self.notebook_key(notebook, name);
        !k.is_empty() && self.store.contains(&k)
    }

    fn set_notebook_value(&mut self, notebook: &str, name: &str, value: SettingValue) {
        let id = self.notebook_group(notebook);
        if !id.is_empty() {
            self.store.set(&group_key(&id, name), value);
        }
    }

    fn adopt_notebook_keys(&mut self, notebook: &str) {
        let clean = self.clean_path(notebook);
        if clean.is_empty() || !self.env.is_dir(&clean) {
            return;
        }
        let id = self.notebook_id(&clean);
        let legacy = self.legacy_notebook_id(&clean);
        let mut has = false;
        if legacy != id {
            let from = format!("{K_NC_NOTEBOOKS}/{legacy}");
            let keys = self.store.child_keys(&from);
            for k in &keys {
                let to = group_key(&id, k);
                if !self.store.contains(&to)
                    && let Some(val) = self.store.get(&format!("{from}/{k}"))
                {
                    self.store.set(&to, val);
                }
            }
            has = !keys.is_empty();
            if has {
                self.store.remove(&from);
            }
        }
        if !has {
            has = !self
                .store
                .child_keys(&format!("{K_NC_NOTEBOOKS}/{id}"))
                .is_empty();
        }
        if has {
            self.record_path(&id, &clean);
        }
    }

    fn notebook_syncs(&self) -> Vec<NotebookSync> {
        let mut recent: HashMap<String, String> = HashMap::new();
        for entry in self.recent_vaults() {
            recent.insert(self.legacy_notebook_id(&entry.path), entry.path.clone());
            recent.insert(self.notebook_id(&entry.path), entry.path);
        }
        let ids = self.store.child_groups(K_NC_NOTEBOOKS);
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            let path = self.raw_string(&group_key(&id, "path"));
            let folder_key = group_key(&id, "folder");
            let has_folder = self.store.contains(&folder_key);
            let folder = self.raw_string_or(&folder_key, DEFAULT_SERVER_FOLDER);
            let enabled = self.raw_bool(&group_key(&id, "enabled"), false);
            let resolved_path = if path.is_empty() {
                recent.get(&id).cloned().unwrap_or_default()
            } else {
                path
            };
            out.push(NotebookSync {
                id,
                path: resolved_path,
                enabled,
                has_folder,
                folder,
            });
        }
        out
    }

    pub fn nextcloud_enabled(&self) -> bool {
        let k = self.notebook_key(&self.current_vault(), "enabled");
        !k.is_empty() && self.raw_bool(&k, false)
    }

    pub fn set_nextcloud_enabled(&mut self, on: bool) {
        let current = self.current_vault();
        let cur = self.nextcloud_enabled();
        if self.store_notebook_value(&current, "enabled", on, &cur) {
            self.emit(SettingsEvent::NextcloudChanged);
        }
    }

    pub fn nextcloud_url(&self) -> String {
        self.raw_string(K_NC_URL)
    }

    pub fn set_nextcloud_url(&mut self, url: &str) {
        let v = url.trim().trim_end_matches('/').to_owned();
        let cur = self.nextcloud_url();
        if self.store_value(K_NC_URL, v, &cur) {
            self.emit(SettingsEvent::NextcloudChanged);
        }
    }

    pub fn nextcloud_user(&self) -> String {
        self.raw_string(K_NC_USER)
    }

    pub fn set_nextcloud_user(&mut self, user: &str) {
        let v = user.trim().to_owned();
        let cur = self.nextcloud_user();
        if self.store_value(K_NC_USER, v, &cur) {
            self.emit(SettingsEvent::NextcloudChanged);
        }
    }

    pub fn nextcloud_folder(&self) -> String {
        let k = self.notebook_key(&self.current_vault(), "folder");
        if k.is_empty() {
            DEFAULT_SERVER_FOLDER.to_owned()
        } else {
            self.raw_string_or(&k, DEFAULT_SERVER_FOLDER)
        }
    }

    pub fn set_nextcloud_folder(&mut self, folder: &str) {
        let mut v = qt_clean_path(folder.trim())
            .trim_start_matches('/')
            .to_owned();
        if v == "." {
            v.clear();
        }
        let current = self.current_vault();
        let cur = self.nextcloud_folder();
        if self.store_notebook_value(&current, "folder", v, &cur) {
            self.emit(SettingsEvent::NextcloudChanged);
        }
    }

    pub fn has_own_nextcloud_folder(&self) -> bool {
        self.has_notebook_value(&self.current_vault(), "folder")
    }

    pub fn proposed_nextcloud_folder(&self) -> String {
        if self.has_own_nextcloud_folder() || self.nextcloud_enabled() {
            return self.nextcloud_folder();
        }
        let notebook = self.current_vault();
        let mut base = String::new();
        if !self.nextcloud_url().is_empty() && !self.clean_path(&notebook).is_empty() {
            let abs = self.absolute_path(&notebook);
            base = server_folder_from_name(file_name(&abs));
        }
        if base.is_empty() {
            base = NEW_ACCOUNT_FOLDER.to_owned();
        }
        let id = self.notebook_id(&notebook);
        let legacy = self.legacy_notebook_id(&notebook);
        let mut taken = Vec::new();
        for n in self.notebook_syncs() {
            if n.id != id && n.id != legacy && (n.has_folder || n.enabled) {
                taken.push(n.folder);
            }
        }
        if self.has_shared_nextcloud() {
            taken.push(self.raw_string_or(K_NC_SHARED_FOLDER, DEFAULT_SERVER_FOLDER));
        }
        let on_windows = self.env.on_windows();
        let mut candidate = base.clone();
        let mut i = 2u32;
        while taken
            .iter()
            .any(|f| folders_overlap(f, &candidate, on_windows))
        {
            candidate = format!("{base} {i}");
            i += 1;
        }
        candidate
    }

    pub fn nextcloud_folder_user(&self, folder: &str) -> String {
        self.nextcloud_folder_user_except(folder, &self.current_vault())
    }

    pub fn nextcloud_folder_user_except(&self, folder: &str, except: &str) -> String {
        let except_id = self.notebook_id(except);
        let except_legacy = self.legacy_notebook_id(except);
        let on_windows = self.env.on_windows();
        for n in self.notebook_syncs() {
            if !n.enabled || n.path.is_empty() || n.id == except_id || n.id == except_legacy {
                continue;
            }
            if !self.env.is_dir(&n.path) || self.notebook_id(&n.path) == except_id {
                continue;
            }
            if folders_overlap(&n.folder, folder, on_windows) {
                return n.path;
            }
        }
        String::new()
    }

    pub fn disable_nextcloud_everywhere(&mut self, except_current: bool) {
        let was_on = self.nextcloud_enabled();
        let current = self.current_vault();
        let current_id = self.notebook_id(&current);
        let current_legacy = self.legacy_notebook_id(&current);
        for n in self.notebook_syncs() {
            let is_current =
                !current_id.is_empty() && (n.id == current_id || n.id == current_legacy);
            if n.enabled && !(except_current && is_current) {
                self.store
                    .set(&group_key(&n.id, "enabled"), SettingValue::Bool(false));
            }
        }
        if self.raw_bool(K_NC_SHARED_ENABLED, false) {
            self.store
                .set(K_NC_SHARED_ENABLED, SettingValue::Bool(false));
        }
        if was_on != self.nextcloud_enabled() {
            self.emit(SettingsEvent::NextcloudChanged);
        }
    }

    pub fn has_shared_nextcloud(&self) -> bool {
        self.store.contains(K_NC_SHARED_ENABLED) || self.store.contains(K_NC_SHARED_FOLDER)
    }

    pub fn record_shared_nextcloud_owner(&mut self, notebook: &str) {
        if !self.has_shared_nextcloud() || self.store.contains(K_NC_SHARED_OWNER) {
            return;
        }
        let clean = self.clean_path(notebook);
        self.store
            .set(K_NC_SHARED_OWNER, SettingValue::String(clean));
    }

    fn claim_shared_nextcloud(&mut self, notebook: &str, synced_remote: &str) -> bool {
        if !self.has_shared_nextcloud() {
            return false;
        }
        let folder = self.raw_string_or(K_NC_SHARED_FOLDER, DEFAULT_SERVER_FOLDER);
        let synced = !synced_remote.is_empty()
            && synced_remote
                == nextcloud_remote(&self.nextcloud_url(), &self.nextcloud_user(), &folder);
        let owner = self.raw_string(K_NC_SHARED_OWNER);
        if !synced && (owner.is_empty() || self.notebook_id(&owner) != self.notebook_id(notebook)) {
            return false;
        }
        if !self.has_notebook_value(notebook, "enabled") {
            let on = self.raw_bool(K_NC_SHARED_ENABLED, false)
                && self
                    .nextcloud_folder_user_except(&folder, notebook)
                    .is_empty();
            self.set_notebook_value(notebook, "enabled", SettingValue::Bool(on));
        }
        if !self.has_notebook_value(notebook, "folder") {
            self.set_notebook_value(notebook, "folder", SettingValue::String(folder));
        }
        self.store.remove(K_NC_SHARED_ENABLED);
        self.store.remove(K_NC_SHARED_FOLDER);
        self.store.remove(K_NC_SHARED_OWNER);
        true
    }

    pub fn notebook_opened(&mut self, notebook: &str, synced_remote: &str) {
        let id = self.notebook_id(notebook);
        if id.is_empty() {
            return;
        }
        self.adopt_notebook_keys(notebook);
        let mut changed = self.claim_shared_nextcloud(notebook, synced_remote);
        if !self.has_notebook_value(notebook, "folder")
            && !self.has_notebook_value(notebook, "enabled")
        {
            let folder = nextcloud_remote_folder(
                &self.nextcloud_url(),
                &self.nextcloud_user(),
                synced_remote,
            );
            if !folder.is_empty() {
                self.set_notebook_value(notebook, "folder", SettingValue::String(folder));
                changed = true;
            }
        }
        if changed && self.notebook_id(&self.current_vault()) == id {
            self.emit(SettingsEvent::NextcloudChanged);
        }
    }

    pub fn sync_interval_minutes(&self) -> i32 {
        self.store
            .get(K_SYNC_INTERVAL)
            .and_then(|v| v.to_i32())
            .map_or(15, |v| v.clamp(0, 24 * 60))
    }

    pub fn set_sync_interval_minutes(&mut self, minutes: i32) {
        let v = minutes.clamp(0, 24 * 60);
        let cur = self.sync_interval_minutes();
        if self.store_value(K_SYNC_INTERVAL, v, &cur) {
            self.emit(SettingsEvent::NextcloudChanged);
        }
    }

    pub fn password_file(&self) -> String {
        format!("{}/secrets/nextcloud-password", self.secrets.data_dir())
    }

    pub fn nextcloud_encrypted(&self) -> bool {
        let k = self.notebook_key(&self.current_vault(), "encrypted");
        !k.is_empty() && self.raw_bool(&k, false)
    }

    pub fn set_nextcloud_encrypted(&mut self, on: bool) {
        let current = self.current_vault();
        let cur = self.nextcloud_encrypted();
        if self.store_notebook_value(&current, "encrypted", on, &cur) {
            self.emit(SettingsEvent::NextcloudChanged);
        }
    }

    fn notebook_key_file(&self, id: &str) -> String {
        format!("{}/secrets/sync-key-{id}", self.secrets.data_dir())
    }

    pub fn has_nextcloud_notebook_key(&self) -> bool {
        !self.nextcloud_notebook_key().is_empty()
    }

    pub fn nextcloud_notebook_key(&self) -> Vec<u8> {
        let id = self.notebook_id(&self.current_vault());
        if id.is_empty() {
            return Vec::new();
        }
        let encoded = self.secrets.read_trimmed(&self.notebook_key_file(&id));
        if encoded.is_empty() {
            return Vec::new();
        }
        base64::decode_lenient(encoded.as_bytes())
    }

    pub fn set_nextcloud_notebook_key(&mut self, key: &[u8]) -> bool {
        let id = self.notebook_id(&self.current_vault());
        if id.is_empty() {
            return false;
        }
        let encoded = if key.is_empty() {
            String::new()
        } else {
            base64::encode(key)
        };
        let path = self.notebook_key_file(&id);
        let ok = self.secrets.write(&path, &encoded);
        self.emit(SettingsEvent::NextcloudChanged);
        ok
    }

    pub fn turn_off_nextcloud_encryption(&mut self, plain_folder: &str) {
        self.set_nextcloud_folder(plain_folder);
        self.set_nextcloud_notebook_key(&[]);
        self.set_nextcloud_encrypted(false);
    }

    pub fn has_nextcloud_password(&self) -> bool {
        self.secrets.has_non_empty(&self.password_file())
    }

    pub fn set_nextcloud_password(&mut self, password: &str) -> bool {
        let had = self.has_nextcloud_password();
        self.password_secret
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .reset(password);
        let path = self.password_file();
        let ok = self.secrets.write(&path, password);
        if if password.is_empty() { had } else { ok } {
            self.emit(SettingsEvent::NextcloudPasswordChanged);
        }
        ok
    }

    pub fn nextcloud_password(&self) -> String {
        let password = self.secrets.read_raw(&self.password_file());
        self.password_secret
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .reset(&password);
        password
    }

    // ---- Generic preferences --------------------------------------------------------------------

    /// Reads `key`, coercing stringified INI values to match the type of `default_value`
    /// (`AppSettings::value`).
    pub fn value(&self, key: &str, default_value: SettingValue) -> SettingValue {
        let Some(v) = self.store.get(key) else {
            return default_value;
        };
        if default_value.is_null() || matches!(default_value, SettingValue::String(_)) {
            return v;
        }
        let SettingValue::String(raw) = &v else {
            return v;
        };
        let text = raw.trim();
        match default_value {
            SettingValue::Bool(_) => match text {
                "true" | "1" => SettingValue::Bool(true),
                "false" | "0" => SettingValue::Bool(false),
                _ => default_value,
            },
            SettingValue::Int(_) => {
                brulion_qt::string_to_i64(text).map_or(default_value, SettingValue::Int)
            }
            SettingValue::Double(_) => {
                brulion_qt::to_double(text).map_or(default_value, SettingValue::Double)
            }
            _ => v,
        }
    }

    pub fn value_bool(&self, key: &str, default: bool) -> bool {
        match self.value(key, SettingValue::Bool(default)) {
            SettingValue::Bool(b) => b,
            other => other.to_bool_qt(default),
        }
    }

    pub fn value_i32(&self, key: &str, default: i32) -> i32 {
        self.value(key, SettingValue::Int(i64::from(default)))
            .to_i32()
            .unwrap_or(default)
    }

    pub fn value_i64(&self, key: &str, default: i64) -> i64 {
        self.value(key, SettingValue::Int(default))
            .to_i64()
            .unwrap_or(default)
    }

    pub fn value_f64(&self, key: &str, default: f64) -> f64 {
        self.value(key, SettingValue::Double(default))
            .to_f64()
            .unwrap_or(default)
    }

    pub fn value_string(&self, key: &str, default: &str) -> String {
        match self.store.get(key) {
            Some(v) => v.to_qstring(),
            None => default.to_owned(),
        }
    }

    pub fn set_value(&mut self, key: &str, value: SettingValue) {
        if self.store.contains(key) && self.store.get(key).as_ref() == Some(&value) {
            return;
        }
        self.store.set(key, value);
        self.emit(SettingsEvent::ValueChanged(key.to_owned()));
    }

    // ---- SearchView's recent searches -----------------------------------------------------------

    pub fn recent_searches(&self) -> Vec<String> {
        let Some(saved) = self.store.get(K_RECENT_SEARCHES) else {
            return Vec::new();
        };
        match saved {
            SettingValue::List(_) | SettingValue::StringList(_) => saved.to_string_list(),
            other => {
                let one = other.to_qstring();
                if one.is_empty() {
                    Vec::new()
                } else {
                    vec![one]
                }
            }
        }
    }

    pub fn remember_search(&mut self, query: &str) -> Vec<String> {
        let q = query.trim();
        if q.is_empty() {
            return self.recent_searches();
        }
        let folded = brulion_text::fold_key(q);
        let mut list = vec![q.to_owned()];
        for r in self.recent_searches() {
            if list.len() >= MAX_RECENT_SEARCHES {
                break;
            }
            if brulion_text::fold_key(&r) != folded {
                list.push(r);
            }
        }
        self.set_value(K_RECENT_SEARCHES, SettingValue::StringList(list.clone()));
        list
    }

    pub fn clear_recent_searches(&mut self) {
        self.set_value(K_RECENT_SEARCHES, SettingValue::StringList(Vec::new()));
    }

    pub fn sync(&mut self) {
        self.store.sync();
    }

    pub fn file_name(&self) -> String {
        self.store.file_name()
    }
}

impl Drop for AppSettings {
    fn drop(&mut self) {
        self.store.sync();
    }
}

// ---- Pure helper functions ----------------------------------------------------------------------

fn clean_path_for(path: &str, on_windows: bool) -> String {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if on_windows {
        qt_clean_path(&trimmed.replace('\\', "/"))
    } else {
        qt_clean_path(trimmed)
    }
}

fn parent_dir(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rfind('/') {
        None => String::new(),
        Some(0) => "/".to_owned(),
        Some(pos) => {
            let p = &trimmed[..pos];
            if p.len() == 2 && p.as_bytes()[1] == b':' {
                format!("{p}/")
            } else {
                p.to_owned()
            }
        }
    }
}

fn id_for_path(env: &dyn SettingsEnv, root: &str) -> String {
    let clean = env.absolute_path(root);
    let mut existing = clean.clone();
    let mut missing: Vec<String> = Vec::new();
    let mut canonical = env.canonical_path(&existing);
    while canonical.is_none() {
        let parent = parent_dir(&existing);
        let name = existing.rsplit('/').next().unwrap_or("").to_owned();
        if parent == existing || name.is_empty() {
            break;
        }
        missing.insert(0, name);
        existing = parent;
        canonical = env.canonical_path(&existing);
    }
    let Some(mut canonical) = canonical else {
        return brulion_text::fnv1a64_hex(clean.as_bytes());
    };
    if !missing.is_empty() {
        if !canonical.ends_with('/') {
            canonical.push('/');
        }
        canonical.push_str(&missing.join("/"));
    }
    brulion_text::fnv1a64_hex(canonical.as_bytes())
}

fn file_name(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return "";
    }
    trimmed.rsplit('/').next().unwrap_or("")
}

fn group_key(id: &str, name: &str) -> String {
    format!("{K_NC_NOTEBOOKS}/{id}/{name}")
}

fn folder_identity(folder: &str, on_windows: bool) -> String {
    let cleaned = clean_path_for(folder, on_windows);
    let mut v = cleaned.trim_matches('/');
    if v.is_empty() || v == "." {
        v = DEFAULT_SERVER_FOLDER;
    }
    case_fold(&nfc(v))
}

fn folders_overlap(a: &str, b: &str, on_windows: bool) -> bool {
    let x = folder_identity(a, on_windows);
    let y = folder_identity(b, on_windows);
    x == y || x.starts_with(&format!("{y}/")) || y.starts_with(&format!("{x}/"))
}

fn server_folder_from_name(name: &str) -> String {
    const FORBIDDEN: &str = "\\/:*?\"<>|";
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if FORBIDDEN.contains(c) || c.is_control() {
            out.push(' ');
        } else {
            out.push(c);
        }
    }
    let simp = simplified(&out);
    let trimmed = simp.trim_matches(|c| c == '.' || c == ' ');
    nfc(trimmed).into_owned()
}

fn one_of(value: &str, choices: &[&str]) -> String {
    if choices.contains(&value) {
        value.to_owned()
    } else {
        choices[0].to_owned()
    }
}

fn clean_color(color: &str) -> String {
    let v = to_lower(color.trim());
    let bytes = v.as_bytes();
    if bytes.len() == 7
        && bytes[0] == b'#'
        && bytes[1..]
            .iter()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
    {
        v
    } else {
        String::new()
    }
}

fn clean_font_scale(scale: f64) -> f64 {
    if scale.is_nan() {
        1.0
    } else {
        scale.clamp(0.85, 1.4)
    }
}

fn known_ids(ids: &[String], known: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for id in ids {
        if known.contains(id) && !out.contains(id) {
            out.push(id.clone());
        }
    }
    out
}

fn normalized_tabs(views: &[String]) -> Vec<String> {
    let known = AppSettings::bottom_nav_views();
    let mut out = known_ids(views, &known);
    out.truncate(BOTTOM_NAV_SLOTS);
    for item in AppSettings::default_bottom_nav_tabs()
        .into_iter()
        .chain(known)
    {
        if out.len() >= BOTTOM_NAV_SLOTS {
            break;
        }
        if !out.contains(&item) {
            out.push(item);
        }
    }
    out
}

fn normalized_sections(ids: &[String]) -> Vec<String> {
    let defaults = AppSettings::sidebar_section_ids();
    let mut out = known_ids(ids, &defaults);
    for item in defaults {
        if !out.contains(&item) {
            out.push(item);
        }
    }
    out
}

fn default_rail() -> Vec<String> {
    [
        "journals",
        "calendar",
        "tasks",
        "|",
        "habits",
        "gym",
        "flashcards",
        "|",
        "allPages",
        "tags",
        "graph",
        "|",
        "search",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect()
}

fn clean_rail(order: &[String]) -> Vec<String> {
    let names = uilayout::default_vocabulary()
        .get("rail")
        .cloned()
        .unwrap_or_default();
    let mut out: Vec<String> = Vec::new();
    for item in order {
        let keep = if item == "|" {
            !out.is_empty() && out.last().is_some_and(|last| last != "|")
        } else {
            names.contains(item) && !out.contains(item)
        };
        if keep {
            out.push(item.clone());
        }
    }
    if out.last().is_some_and(|last| last == "|") {
        out.pop();
    }
    out
}

fn day_choice(days: &str) -> String {
    if matches!(days, "1" | "3" | "7" | "30") {
        days.to_owned()
    } else {
        "never".to_owned()
    }
}

fn days_of(choice: &str) -> i32 {
    if choice == "never" {
        0
    } else {
        brulion_qt::string_to_i32(choice).unwrap_or(0)
    }
}

fn valid_agent_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 40
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn id_part(name: &str) -> String {
    let mut out = String::new();
    for c in to_lower(name).chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-');
    left(trimmed, 20).to_owned()
}

fn free_agent_id(base: &str, agents: &[AgentConfig]) -> String {
    let taken = |id: &str| agents.iter().any(|a| a.id == id);
    if !taken(base) {
        return base.to_owned();
    }
    for n in 2u32.. {
        let id = format!("{base}-{n}");
        if !taken(&id) {
            return id;
        }
    }
    unreachable!()
}

fn agent_rows_json(agents: &[AgentConfig]) -> Vec<JsonValue> {
    let mut rows = Vec::with_capacity(agents.len());
    for a in agents {
        let mut row = JsonObject::new();
        row.insert("id", a.id.as_str());
        row.insert("name", a.name.as_str());
        row.insert("command", a.command.as_str());
        row.insert("tools", a.tools);
        if a.is_remote() {
            row.insert("url", a.url.as_str());
            row.insert("remote", a.remote.as_str());
            row.insert("host", a.host.as_str());
            row.insert("root", a.root.as_str());
        }
        if !a.options.is_empty() {
            row.insert("options", JsonValue::Object(a.options.clone()));
        }
        if !a.known.is_empty() {
            row.insert("known", JsonValue::Array(a.known.clone()));
        }
        if a.app_access {
            row.insert("app", true);
        }
        rows.push(JsonValue::Object(row));
    }
    rows
}

fn right_utf16(s: &str, n: usize) -> &str {
    let total = utf16_len(s);
    if n >= total {
        return s;
    }
    let mut acc = 0usize;
    let mut start = s.len();
    for (idx, ch) in s.char_indices().rev() {
        let w = ch.len_utf16();
        if acc + w > n {
            break;
        }
        acc += w;
        start = idx;
    }
    &s[start..]
}

fn make_recent_entry(path: String, name: String, last_opened: String) -> RecentVaultEntry {
    let display_name = if name.is_empty() {
        file_name(&path).to_owned()
    } else {
        name
    };
    RecentVaultEntry {
        path,
        name: display_name,
        last_opened,
    }
}

fn format_iso_datetime(dt: DateTime) -> String {
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        dt.year(),
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute(),
        dt.second()
    )
}

fn parse_h_mm(text: &str) -> Option<(u8, u8)> {
    let (h_str, m_str) = text.split_once(':')?;
    if !(1..=2).contains(&h_str.len())
        || m_str.len() != 2
        || !h_str.bytes().all(|b| b.is_ascii_digit())
        || !m_str.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let h: u8 = h_str.parse().ok()?;
    let m: u8 = m_str.parse().ok()?;
    if h <= 23 && m <= 59 {
        Some((h, m))
    } else {
        None
    }
}

fn clean_notebook_config(
    config: &BTreeMap<String, SettingValue>,
) -> BTreeMap<String, SettingValue> {
    let mut out = BTreeMap::new();
    for name in ["journalMode", "pageMode"] {
        if let Some(mode) = config.get(name).map(SettingValue::to_qstring)
            && (mode == "outline" || mode == "document")
        {
            out.insert(name.to_owned(), SettingValue::String(mode));
        }
    }
    if let Some(day) = config.get("weekStartsOn").and_then(SettingValue::to_i32)
        && matches!(day, 1 | 6 | 7)
    {
        out.insert("weekStartsOn".to_owned(), SettingValue::Int(i64::from(day)));
    }
    if let Some(raw_time) = config
        .get("defaultReminderTime")
        .map(SettingValue::to_qstring)
        && let Some((h, m)) = parse_h_mm(raw_time.trim())
    {
        out.insert(
            "defaultReminderTime".to_owned(),
            SettingValue::String(format!("{h:02}:{m:02}")),
        );
    }
    if let Some(fmt_raw) = config
        .get("journalFileFormat")
        .map(SettingValue::to_qstring)
    {
        let format = fmt_raw.trim();
        if matches!(format, "yyyy-MM-dd" | "yyyy_MM_dd" | "dd.MM.yyyy") {
            out.insert(
                "journalFileFormat".to_owned(),
                SettingValue::String(format.to_owned()),
            );
        }
    }
    out
}
