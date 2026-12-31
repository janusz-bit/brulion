//! Application settings, reminder sound defaults, theme pages, CSS snippets, hotkeys, workspaces, vault config, UI layout DSL, and media model payloads.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{
    AccentName, NoteMode, OutlineStyle, ScreenSecurityMode, ThemeMode, UiDensity, UiLanguage,
};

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

/// Default width of the desktop page-tree sidebar (px).
pub const DEFAULT_SIDEBAR_WIDTH: i32 = 248;
/// Minimum allowed width of the desktop page-tree sidebar (px).
pub const MIN_SIDEBAR_WIDTH: i32 = 200;
/// Maximum allowed width of the desktop page-tree sidebar (px).
pub const MAX_SIDEBAR_WIDTH: i32 = 420;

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

pub(super) fn default_true() -> bool {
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

pub(super) fn default_light_surface() -> String {
    "papier2".to_string()
}

pub(super) fn default_dark_surface() -> String {
    "nocny2".to_string()
}

pub(super) fn default_interface_scale() -> i32 {
    100
}

fn default_sidebar_width() -> i32 {
    DEFAULT_SIDEBAR_WIDTH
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
    /// Device-local width of the desktop page-tree sidebar in pixels (`200..=420`, default `248`).
    #[serde(default = "default_sidebar_width")]
    pub sidebar_width: i32,
    /// Device-local toggle to show all non-hidden vault file types (`.canvas`, `.base`, `.pdf`,
    /// `.excalidraw.md`, and attachments) inside their real folders in `tree.list` / `PageTree`.
    #[serde(default)]
    pub show_all_file_types: bool,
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
    // Off until the user opts in: embedded X posts, YouTube videos, and Vimeo/Spotify/SoundCloud/
    // Loom embeds stay offline cards until explicitly clicked or auto-loaded lazily when visible
    // (docs/PRIVACY.md, docs/SYNTAX.md).
    #[serde(default)]
    pub auto_load_x_embeds: bool,
    #[serde(default, rename = "autoLoadYouTubeEmbeds")]
    pub auto_load_youtube_embeds: bool,
    #[serde(default)]
    pub auto_load_media_embeds: bool,
    #[serde(default)]
    pub auto_load_social_embeds: bool,
    // Off until the user opts in: standalone external web bookmark URLs make zero metadata
    // fetches until explicitly clicked or auto-loaded lazily via SSRF-guarded Rust fetching
    // (docs/PRIVACY.md, docs/THREAT_MODEL.md, docs/SYNTAX.md).
    #[serde(default)]
    pub auto_load_link_previews: bool,
    // Off until the user opts in: pasted/shared public links are archived offline (post text,
    // images into assets/, and full article notes for web pages) only when explicitly enabled or
    // triggered per card (docs/PRIVACY.md, docs/THREAT_MODEL.md, docs/SYNTAX.md).
    #[serde(default)]
    pub auto_save_links_offline: bool,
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
            sidebar_width: DEFAULT_SIDEBAR_WIDTH,
            show_all_file_types: false,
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
            auto_load_media_embeds: false,
            auto_load_social_embeds: false,
            auto_load_link_previews: false,
            auto_save_links_offline: false,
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
    pub sidebar_width: Option<i32>,
    #[serde(default)]
    pub show_all_file_types: Option<bool>,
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
    pub auto_load_media_embeds: Option<bool>,
    #[serde(default)]
    pub auto_load_social_embeds: Option<bool>,
    #[serde(default)]
    pub auto_load_link_previews: Option<bool>,
    #[serde(default)]
    pub auto_save_links_offline: Option<bool>,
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
