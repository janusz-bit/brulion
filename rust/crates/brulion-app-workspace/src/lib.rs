//! Brulion's UI-free Workspace coordinator and vault-view controllers (`src/app/shell/`).
//!
//! Pure Rust state machines and controllers targeting Tauri v2, WebAssembly, and CLI hosts,
//! with narrow traits for platform services ([`host::WorkspacePlatform`]) and sibling
//! sub-controllers ([`host::WorkspaceSubsystems`]).
//!
//! | Module | C++ | What |
//! |---|---|---|
//! | [`workspace`] | `workspace.{h,cpp}` | [`Workspace`] coordinator, vault/index/cache lifecycle, files, attachments, drawings, config, settings note, routes, journals, periodic notes, capture, sidebar lists, [`SharedWorkspace`] (`EditorHost`) |
//! | [`host`] | `workspace.h`, `workspaceintegration.h` | [`WorkspacePlatform`], [`WorkspaceEvent`], narrow hooks for sibling sub-controllers |
//! | [`folders`] | `workspacefolders.cpp` | Folders, renames, moves, incremental relocation-impact planning |
//! | [`history`] | `workspacehistory.cpp` | Version history snapshots, trash items, unreferenced files cleanup |
//! | [`query`] | `workspacequery.cpp` | Cached calendars, day plan, search, backlinks, tags, queries, Dataview, Views, task status & clocks |
//! | [`pictures`] | `workspacepictures.cpp` | Remote web-picture cache/fetcher consent state machine and AI image preparation |
//! | [`pdf`] | `workspacepdf.cpp`, `externalfiles.cpp`, `pdftextlayer.cpp` | External-file allow-list, PDF thumbnails, annotations, drawings on/beside PDFs, OCR text layer |
//! | [`clipboard`] | `workspaceclipboard.cpp` | Clipboard HTML export and HTML-to-Markdown paste conversion |
//! | [`camera`] | `workspacecamera.{h,cpp}` | Camera photo & document-scan capture orchestration |
//! | [`git`] | `workspacegit.{h,cpp}` | One-click Git status → commit → fetch → rebase → push sync controller |
//! | [`integration`] | `workspaceintegration.{h,cpp}` | Integration settings orchestration, Syncthing key migration, background checks |
//! | [`app_extensions`] | `workspaceapp.cpp` | Extension UI contributions, themes, input rules, tag styles, live console code, route hooks |
//! | [`cleanupselection`] | `cleanupselection.{h,cpp}` | Cleanup dialog selection, kind filtering, total bytes |
//! | [`replacesession`] | `replacesession.{h,cpp}` | Whole-notebook search & replace session with debounced scan, flat rows, and undo |

#![forbid(unsafe_code)]

pub mod app_extensions;
pub mod camera;
pub mod cleanupselection;
pub mod clipboard;
pub mod folders;
pub mod git;
pub mod history;
pub mod host;
pub mod integration;
pub mod pdf;
pub mod pictures;
pub mod query;
pub mod replacesession;
pub mod workspace;

pub use app_extensions::{
    AppExtensionsEvent, CONSOLE_ID, EngineSnapshot, LiveEntry, ROUTE_HOOK_DELAY_MS,
    WorkspaceAppExtensions,
};
pub use camera::{
    CameraEvent, CapturedPhoto, NullScanStore, PAGE_PHOTO_PREFIX, PhotoCamera, PhotoTakenHandler,
    SCAN_PHOTO_PREFIX, ScanSessionStore, WorkspaceCamera, is_editor_photo, note_of,
};
pub use cleanupselection::{CleanupEvent, CleanupKind, CleanupSelection, UnreferencedFileRow};
pub use folders::{IMPACT_SLICE_MS, SubfolderEntry};
pub use git::{GitEvent, WorkspaceGit};
pub use history::{
    HistoryRow, TrashItemRow, write_bytes_keeping_history, write_text_keeping_history,
};
pub use host::{
    AiImage, ApplicationState, AttachmentsHook, BackupsHook, CalendarsHook, ChatsHook,
    CodeThreadsHook, CommentsHook, DeviceFolderConfig, EncryptionHook, ExtensionsHook, GitHubHook,
    NextcloudConfig, NotificationKind, NotificationPost, NotificationsHook, NullHook, NullPlatform,
    OpenResult, PdfThumbnailEntry, PdfThumbnailState, RemindersHook, SemanticHook, SyncHook,
    SyncthingConfig, WorkspaceEvent, WorkspacePlatform, WorkspaceSubsystems, format_iso_datetime,
};
pub use integration::{
    AppSettingsStore, BackgroundCheckTarget, IntegrationAction, IntegrationSettings,
    SecretFileStore, WorkspaceIntegration, normalized_background_interval, set_syncthing_api_key,
    syncthing_api_key, syncthing_key_file,
};
pub use pdf::{
    DrawingOnPdfEntry, EXTERNAL_FILE_HEAD_BYTES, EmbeddedDrawingResult, ExternalFileType,
    PdfAnnotationHit, PdfArea, PreparedDrawing, external_file_type, text_layer_of,
};
pub use pictures::{
    AI_PICTURE_FILE_BYTES, AI_PICTURE_SIDE, BROWSER_CACHE_BYTES, CachedDataUrl, MemoryCacheFs,
    NullPictureHttp, WebPicturesManager, data_url_of, file_url_from_local_path,
    picture_mime_for_format, prepare_ai_picture,
};
pub use query::{
    BacklinkRow, DayPlanRow, JournalEntry, MAX_CACHED_QUERIES, MAX_CACHED_QUERY_MATCHES,
    MAX_CACHED_RANGES, TagRow, UnlinkedRefRow, qtjson_object_to_value_map,
    qtjson_value_to_markdown, status_from_name,
};
pub use replacesession::{
    ReplaceEvent, ReplaceRowData, ReplaceRowKind, ReplaceSession, SCAN_DEBOUNCE_MS, SLICE_MS,
};
pub use workspace::{
    INDEX_SLICE_MS, LOAD_NOTIFY_MS, MAX_ATTACHMENT_BYTES, MAX_RECENT_PAGES, PageEntry,
    PictureAttachmentRow, SharedWorkspace, SwitcherEntry, TextStart, Workspace,
    utf8_complete_prefix,
};
