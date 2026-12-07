//! Host traits, sub-controller hooks, platform abstractions, and events for [`crate::Workspace`].
//!
//! `Workspace` coordinates the open notebook (`Vault` + `VaultIndex`) alongside sibling
//! controllers ported in other Phase 7 crates (sync, reminders, calendars, backups, extensions,
//! chats, GitHub, comments, attachments, semantic search, notifications, Code threads,
//! encryption) and platform services (opening URLs/files, PDF rendering/thumbnails, picture
//! codec, local files). All of those cross narrow traits here so `brulion-app-workspace` stays
//! 100% pure Rust, UI-free, and independent of Qt, Tauri, or WASM.

use std::fmt;

use brulion_app_editor::host::{EmbeddableView, HostEvent, MacroSuggestion, ValueMap};
use brulion_app_editor::inputrules::InputRule;
use brulion_attachments::Page as AttachmentPage;
use brulion_markdown::{MacroSpan, MacroView, MacroViewState, TagStyle};
use brulion_reminders::ScheduledNotification;
use brulion_util::pixels::Pixels;
use brulion_vault::VaultChange;
use jiff::civil::{Date, DateTime};

/// What the app's lifecycle state is (`Qt::ApplicationState` reduced to foreground vs background).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ApplicationState {
    Active,
    Inactive,
}

/// Result of handing a notebook attachment to an external application (`platform::OpenResult`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OpenResult {
    Opened,
    /// Browser blocked a new tab and downloaded the file instead.
    Blocked,
    /// No app on this device opens this file type.
    NoApp,
    Failed,
}

/// State of a PDF page thumbnail (`pdfview::PdfThumbnails::State`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PdfThumbnailState {
    Loading,
    Ready,
    Failed,
    #[default]
    Unsupported,
}

/// Entry returned by the platform PDF thumbnailer (`pdfview::PdfThumbnails::Entry`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PdfThumbnailEntry {
    pub state: PdfThumbnailState,
    /// Cached PNG file path on disk (empty when kept in memory or not ready).
    pub file: String,
    pub pixel_width: u32,
    pub pixel_height: u32,
    pub pages: u32,
    pub page_width: f64,
    pub page_height: f64,
    /// Machine error code: "locked", "unreadable", "nopages", "cache", or "".
    pub error: String,
}

/// A picture prepared for an AI model (`ai::Image`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiImage {
    pub bytes: Vec<u8>,
    pub mime_type: String,
}

/// Nextcloud sync settings passed to the sync sub-controller (`NextcloudSettings`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NextcloudConfig {
    pub enabled: bool,
    pub url: String,
    pub user: String,
    pub folder: String,
    pub shared_with: String,
    pub interval_minutes: i32,
    pub password: String,
    pub encrypted: bool,
    pub notebook_key: Vec<u8>,
}

/// Device-folder sync settings (`DeviceFolderSettings`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DeviceFolderConfig {
    pub address: String,
    pub name: String,
}

/// Syncthing status settings (`SyncthingSettings`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SyncthingConfig {
    pub api_key: String,
    pub url: String,
}

/// Kind of notification recorded in `NotificationCenter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NotificationKind {
    Reminder,
    Timer,
    Extension,
}

/// A notification posted through `NotificationCenter`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NotificationPost {
    pub kind: NotificationKind,
    pub id: String,
    pub sender: String,
    pub title: String,
    pub text: String,
    pub open_path: String,
}

impl Default for NotificationKind {
    fn default() -> Self {
        Self::Reminder
    }
}

/// Events emitted by [`crate::Workspace`] (replacing Qt signals).
#[derive(Debug, Clone, PartialEq)]
pub enum WorkspaceEvent {
    OpenChanged(bool),
    IndexingChanged(bool),
    IndexProgressChanged(f64),
    ReadyChanged,
    MemoryFreed,
    TrashChanged,
    RevisionChanged(i64),
    NamesRevisionChanged(i64),
    PropertiesRevisionChanged(i64),
    ConfigChanged,
    FavoritesChanged,
    RecentPagesChanged,
    WebPicturesShownChanged(bool),
    TaskStatusHistoryChanged(bool),
    FollowsOutsideLinksChanged(bool),
    FilesChanged(Vec<String>),
    FileListChanged,
    PathRenamed {
        old_path: String,
        new_path: String,
    },
    FolderRenamed {
        old_path: String,
        new_path: String,
    },
    PathRemoved(String),
    NavigationRequested {
        route: ValueMap,
        new_pane: bool,
    },
    AutomationUriRequested(String),
    ErrorOccurred(String),
    NoticeOccurred(String),
    MoveImpactReady {
        path: String,
        target_folder: String,
        impact: ValueMap,
    },
    /// Start or stop the index chunk timer (`Workspace::index_chunk`).
    StartIndexTimer(u64),
    StopIndexTimer,
    /// Start or stop the load-notify coalesce timer (`Workspace::flush_load_changes`).
    StartLoadNotifyTimer(u64),
    StopLoadNotifyTimer,
    /// Start or stop the incremental move-impact timer (`Workspace::move_impact_step`).
    StartImpactTimer,
    StopImpactTimer,
    /// EditorHost signals relayed to open editors.
    Host(HostEvent),
}

// ---- Platform services trait -------------------------------------------------------------------

/// Platform services lent to [`crate::Workspace`] (URLs, external files, PDFs, picture codec,
/// local files outside the vault).
pub trait WorkspacePlatform: fmt::Debug {
    fn is_wasm(&self) -> bool {
        false
    }

    fn is_android(&self) -> bool {
        false
    }

    fn cache_dir(&self) -> String {
        String::new()
    }

    /// Open an external `http(s):` or `mailto:` URL.
    fn open_url(&self, _url: &str) {}

    /// Hand an attachment file to the system app or a browser tab.
    fn open_file_externally(
        &self,
        _file: &str,
        _mime: &str,
        _name: &str,
        _bytes: &[u8],
    ) -> OpenResult {
        OpenResult::Failed
    }

    /// Built-in PDF renderer available (`platform::pdfAvailable`).
    fn pdf_available(&self) -> bool {
        false
    }

    /// Built-in PDF text extraction available (`platform::pdfTextAvailable`).
    fn pdf_text_available(&self) -> bool {
        false
    }

    /// Look up or start rendering a thumbnail for page `page` (1-based) of `file`.
    fn pdf_thumbnail(&self, _file: &str, _size: i64, _mtime: i64, _page: u32) -> PdfThumbnailEntry {
        PdfThumbnailEntry::default()
    }

    /// Close cached PDF readers for `file` (before writing/moving/deleting it).
    fn forget_pdf_reader(&self, _file: &str) {}

    /// Close all idle PDF readers (before moving/deleting a folder).
    fn close_idle_pdf_readers(&self) {}

    /// Whether this device can decode pictures of the format named by `path`.
    fn can_decode_picture_format(&self, path: &str) -> bool {
        matches!(
            brulion_app_editor::picture::picture_format_name(path)
                .to_lowercase()
                .as_str(),
            "png" | "jpg" | "jpeg" | "gif" | "bmp" | "svg" | "webp" | "ico"
        )
    }

    /// Whether the build bundles the Lucide app icon `name`.
    fn has_app_icon(&self, _name: &str) -> bool {
        true
    }

    /// Decode picture bytes upright and fitted to `max_side` pixels on the longer side.
    fn decode_picture(&self, _bytes: &[u8], _format: &str, _max_side: u32) -> Option<Pixels> {
        None
    }

    /// Encode flattened pixels as `format` ("jpeg" or "png").
    fn encode_picture(&self, _pixels: &Pixels, _format: &str, _quality: i32) -> Option<Vec<u8>> {
        None
    }

    /// Resolve an Android `content://` document URI to a local file path inside `root`, if any.
    fn local_path_of_document(&self, _uri: &str, _root: &str) -> Option<String> {
        None
    }

    /// Read a local file outside the vault (up to `max_bytes`).
    fn read_local_file(&self, _path: &str, _max_bytes: u64) -> Option<Vec<u8>> {
        None
    }

    /// Whether a local path outside the vault exists and is a regular file.
    fn local_file_exists(&self, _path: &str) -> bool {
        false
    }

    /// Remove a local file outside the vault (e.g., a camera cache file).
    fn remove_local_file(&self, _path: &str) -> bool {
        false
    }

    /// Resolve symlinks / canonicalize an absolute local path.
    fn canonical_path(&self, path: &str) -> Option<String> {
        Some(brulion_qt::clean_path(&path.replace('\\', "/")))
    }

    /// Whether a path on the local file system is a directory.
    fn local_is_dir(&self, _path: &str) -> bool {
        false
    }

    /// Read the first `max_bytes` of a local file (for external-file magic checks, etc.).
    fn read_local_head(&self, path: &str, max_bytes: usize) -> Vec<u8> {
        self.read_local_file(path, max_bytes as u64)
            .map(|mut b| {
                b.truncate(max_bytes);
                b
            })
            .unwrap_or_default()
    }
}

/// Default no-op platform implementation for tests and headless environments.
#[derive(Debug, Default, Clone, Copy)]
pub struct NullPlatform;

impl WorkspacePlatform for NullPlatform {}

// ---- Narrow traits for sibling sub-controllers -------------------------------------------------

/// Narrow hook for `WorkspaceSync` (ported in a sibling crate).
pub trait SyncHook: fmt::Debug {
    fn attach(&mut self, _vault_id: &str, _root_path: &str) {}
    fn detach(&mut self) {}
    fn set_language(&mut self, _language: &str) {}
    fn notify_local_change(&mut self) {}
    fn active(&self) -> bool {
        false
    }
    fn uses_device_folder(&self) -> bool {
        false
    }
    fn device_folder_address(&self) -> String {
        String::new()
    }
    fn current_dav_url(&self) -> String {
        String::new()
    }
    fn device_name(&self) -> String {
        String::new()
    }
    fn app_status(&self) -> String {
        String::new()
    }
    fn sync_now(&mut self) {}
    fn set_device_name(&mut self, _name: &str) {}
    fn set_nextcloud(&mut self, _config: NextcloudConfig) {}
    fn set_device_folder(&mut self, _config: DeviceFolderConfig) {}
    fn set_syncthing(&mut self, _config: SyncthingConfig) {}
}

/// Narrow hook for `WorkspaceReminders` (ported in a sibling crate).
pub trait RemindersHook: fmt::Debug {
    fn attach(&mut self, _vault_id: &str, _root_path: &str) {}
    fn detach(&mut self) {}
    fn start(&mut self) {}
    fn set_language(&mut self, _language: &str) {}
    fn cancel_all(&mut self) {}
    fn resend_soon(&mut self) {}
    fn set_enabled(&mut self, _enabled: bool) {}
    fn set_alarm_ring_minutes(&mut self, _minutes: i32) {}
    fn set_snooze_minutes(&mut self, _minutes: i32) {}
    fn set_notify_missed(&mut self, _notify: bool) {}
    fn is_running(&self) -> bool {
        false
    }
    fn done_target(&self) -> String {
        String::new()
    }
    fn snooze_notification(&mut self, _n: &ScheduledNotification, _minutes: i32) {}
    fn complete_notification(&mut self, _n: &ScheduledNotification, _day: Date) {}
    fn send_test_notification(&mut self, _title: &str, _body: &str) {}
    fn show_notification(&mut self, _id: &str, _title: &str, _body: &str) {}
}

/// Narrow hook for `WorkspaceExtensions` (ported in a sibling crate).
pub trait ExtensionsHook: fmt::Debug {
    fn attach(&mut self, _vault_id: &str, _root_path: &str) {}
    fn detach(&mut self) {}
    fn set_language(&mut self, _language: &str) {}
    fn index_ready(&mut self) {}
    fn notes_changing(&mut self, _changes: &[VaultChange]) {}
    fn notes_changed(&mut self, _paths: &[String]) {}
    fn saved_by_editor(&mut self, _path: &str, _content: &str, _expected: Option<&str>) {}
    fn with_macro_texts(&self, markdown: &str, _from_path: &str) -> String {
        markdown.to_owned()
    }
    fn macro_view(&self, _macro_span: &MacroSpan, _path: &str) -> MacroView {
        MacroView {
            state: MacroViewState::Unknown,
            ..MacroView::default()
        }
    }
    fn macro_suggestions(&self, _prefix: &str, _limit: usize) -> Vec<MacroSuggestion> {
        Vec::new()
    }
    fn embeddable_views(&self) -> Vec<EmbeddableView> {
        Vec::new()
    }
    fn template_variable(
        &mut self,
        _extension: &str,
        _name: &str,
        _arguments: &str,
        _context: &ValueMap,
    ) -> Option<String> {
        None
    }
    fn input_rules(&self) -> Vec<InputRule> {
        Vec::new()
    }
    fn tag_styles(&self) -> Vec<(String, TagStyle)> {
        Vec::new()
    }
}

/// Narrow hook for `WorkspaceBackups`.
pub trait BackupsHook: fmt::Debug {
    fn attach(&mut self, _vault_id: &str, _notebook_name: &str, _default_folder: &str) {}
    fn detach(&mut self) {}
    fn start(&mut self) {}
    fn set_language(&mut self, _language: &str) {}
    fn application_active(&mut self) {}
}

/// Narrow hook for `WorkspaceCalendars`.
pub trait CalendarsHook: fmt::Debug {
    fn attach(&mut self, _vault_id: &str, _root_path: &str) {}
    fn detach(&mut self) {}
    fn set_language(&mut self, _language: &str) {}
    fn notify_changes(&mut self, _changes: &[VaultChange]) {}
    fn set_app_active(&mut self, _active: bool) {}
    fn set_browser(&mut self, _is_browser: bool) {}
    fn set_secrets_folder(&mut self, _folder: &str) {}
}

/// Narrow hook for `WorkspaceChats`.
pub trait ChatsHook: fmt::Debug {
    fn reset(&mut self) {}
    fn set_notify_mode(&mut self, _mode: &str) {}
    fn set_pinned(&mut self, _path: &str, _pinned: bool) -> bool {
        false
    }
    fn set_archived(&mut self, _path: &str, _archived: bool) -> bool {
        false
    }
    fn agents_notes_changing(&mut self, _changes: &[VaultChange]) {}
}

/// Narrow hook for `WorkspaceGitHub`.
pub trait GitHubHook: fmt::Debug {
    fn attach(&mut self, _vault_id: &str, _root_path: &str) {}
    fn detach(&mut self) {}
    fn set_language(&mut self, _language: &str) {}
    fn set_app_active(&mut self, _active: bool) {}
    fn linked(&self) -> bool {
        false
    }
    fn app_status(&self) -> String {
        String::new()
    }
    fn pull(&mut self) {}
    fn set_browser(&mut self, _is_browser: bool) {}
    fn set_notebooks_root(&mut self, _root: &str) {}
    fn set_token_file(&mut self, _file: &str) {}
}

/// Narrow hook for `WorkspaceComments`.
pub trait CommentsHook: fmt::Debug {
    fn attach(&mut self, _vault_id: &str, _root_path: &str) {}
    fn detach(&mut self) {}
    fn set_language(&mut self, _language: &str) {}
}

/// Narrow hook for `AttachmentIndexer`.
pub trait AttachmentsHook: fmt::Debug {
    fn attach(
        &mut self,
        _vault_id: &str,
        _root_path: &str,
        _cache_dir: &str,
        _manifest_path: &str,
    ) {
    }
    fn detach(&mut self) {}
    fn start(&mut self) {}
    /// Return OCR/text page `page` (1-based) of attachment `file`.
    fn page(&self, _file: &str, _page: usize) -> Option<AttachmentPage> {
        None
    }
}

/// Narrow hook for `SemanticSearch`.
pub trait SemanticHook: fmt::Debug {
    fn attach(&mut self, _vault_id: &str) {}
    fn detach(&mut self) {}
    fn start(&mut self) {}
}

/// Narrow hook for `NotificationCenter`.
pub trait NotificationsHook: fmt::Debug {
    fn attach(&mut self, _vault_id: &str) {}
    fn detach(&mut self) {}
    fn record(
        &mut self,
        _kind: NotificationKind,
        _id: &str,
        _title: &str,
        _body: &str,
        _path: &str,
    ) {
    }
    fn post(&mut self, _post: &NotificationPost) -> String {
        String::new()
    }
}

/// Narrow hook for `CodeThreads`.
pub trait CodeThreadsHook: fmt::Debug {
    fn settle(&mut self, _path: &str) -> bool {
        false
    }
    fn unsettle(&mut self, _path: &str) -> bool {
        false
    }
    fn wake(&mut self, _path: &str) -> bool {
        false
    }
}

/// Narrow hook for `WorkspaceEncryption`.
pub trait EncryptionHook: fmt::Debug {
    fn page_name(&self, path: &str) -> String {
        let base = brulion_util::paths::basename(path);
        match base.rfind('.') {
            Some(dot) if dot > 0 => base[..dot].to_owned(),
            _ => base.to_owned(),
        }
    }
}

/// Default no-op implementation of every sub-controller hook.
#[derive(Debug, Default, Clone, Copy)]
pub struct NullHook;

impl SyncHook for NullHook {}
impl RemindersHook for NullHook {}
impl ExtensionsHook for NullHook {}
impl BackupsHook for NullHook {}
impl CalendarsHook for NullHook {}
impl ChatsHook for NullHook {}
impl GitHubHook for NullHook {}
impl CommentsHook for NullHook {}
impl AttachmentsHook for NullHook {}
impl SemanticHook for NullHook {}
impl NotificationsHook for NullHook {}
impl CodeThreadsHook for NullHook {}
impl EncryptionHook for NullHook {}

/// Bundle of narrow hooks to sibling sub-controllers owned or coordinated by [`crate::Workspace`].
pub struct WorkspaceSubsystems {
    pub sync: Box<dyn SyncHook>,
    pub reminders: Box<dyn RemindersHook>,
    pub extensions: Box<dyn ExtensionsHook>,
    pub backups: Box<dyn BackupsHook>,
    pub calendars: Box<dyn CalendarsHook>,
    pub chats: Box<dyn ChatsHook>,
    pub github: Box<dyn GitHubHook>,
    pub comments: Box<dyn CommentsHook>,
    pub attachments: Box<dyn AttachmentsHook>,
    pub semantic: Box<dyn SemanticHook>,
    pub notifications: Box<dyn NotificationsHook>,
    pub code_threads: Box<dyn CodeThreadsHook>,
    pub encryption: Box<dyn EncryptionHook>,
}

impl Default for WorkspaceSubsystems {
    fn default() -> Self {
        Self {
            sync: Box::new(NullHook),
            reminders: Box::new(NullHook),
            extensions: Box::new(NullHook),
            backups: Box::new(NullHook),
            calendars: Box::new(NullHook),
            chats: Box::new(NullHook),
            github: Box::new(NullHook),
            comments: Box::new(NullHook),
            attachments: Box::new(NullHook),
            semantic: Box::new(NullHook),
            notifications: Box::new(NullHook),
            code_threads: Box::new(NullHook),
            encryption: Box::new(NullHook),
        }
    }
}

impl fmt::Debug for WorkspaceSubsystems {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkspaceSubsystems")
            .field("sync", &self.sync)
            .field("reminders", &self.reminders)
            .field("extensions", &self.extensions)
            .field("backups", &self.backups)
            .field("calendars", &self.calendars)
            .field("chats", &self.chats)
            .field("github", &self.github)
            .field("comments", &self.comments)
            .field("attachments", &self.attachments)
            .field("semantic", &self.semantic)
            .field("notifications", &self.notifications)
            .field("code_threads", &self.code_threads)
            .field("encryption", &self.encryption)
            .finish()
    }
}

/// Format a civil date-time as `YYYY-MM-DDTHH:MM:SS` (matching C++ `isoOf`).
pub fn format_iso_datetime(dt: DateTime) -> String {
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        dt.year(),
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute(),
        dt.second(),
    )
}
