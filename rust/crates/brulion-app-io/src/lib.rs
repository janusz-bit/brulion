//! UI-free IO controllers and helpers — the Phase 7 Rust port of `src/app/io/`:
//!
//! * [`conflictresolver`] (`conflictresolver.{h,cpp}`) — conflict list, merge-base selection,
//!   three-way merge view hunks, Excalidraw drawing union, JSON Canvas merge, binary conflicts,
//!   and staleness checks
//! * [`exportcontroller`] (`exportcontroller.{h,cpp}`) — vault/folder/page export orchestration
//!   (ZIP, HTML site, single HTML with optional password protection, Markdown, Pandoc, PDF, DOCX,
//!   EPUB), web-picture caching/fetching, saving, and printing
//! * [`fileexchange`] (`fileexchange.{h,cpp}`) — local/document-provider file gathering, staging,
//!   bounds enforcement, and URL/path helpers
//! * [`importcontroller`], [`importcsv`], [`importtexts`] (`importcontroller.{h,cpp}`,
//!   `importcsv.cpp`, `importtexts.cpp`) — importer catalog, auto-detection, preview, CSV/Airtable
//!   column mapping, chunked writing with collision renames and journal appending
//! * [`mstodoimport`] (`mstodoimport.{h,cpp}`) — Microsoft To Do and OneNote device-code OAuth
//!   and notebook download controller
//! * [`tokenimport`] (`tokenimport.{h,cpp}`) — Todoist, Airtable (base/table selection), and CSV
//!   attachment URL download controllers
//! * [`publishcontroller`] (`publishcontroller.{h,cpp}`) — target CRUD, secrets files, scope
//!   editing, dry-run planning, chunked file reading, site building, publishing, and unpublishing
//! * [`syncsetup`] (`syncsetup.{h,cpp}`) — Nextcloud WebDAV setup/probing/folder creation and
//!   Syncthing setup/`.stignore` management
//! * [`syncviews`] (`syncviews.{h,cpp}`) — sync run detail view model and IO list helpers
//! * [`ioselftest`] (`ioselftest.{h,cpp}`) — UI-free IO self-test scenario runner
//! * [`host`] — narrow R7 host traits (`WorkspaceHost`, `WebPictureHost`, `ExportPlatformHost`,
//!   `IoSettingsHost`), `PickCollector`, formatting, and fuzzy ranking
//! * [`testing`] — deterministic in-memory fakes for every host seam

#![forbid(unsafe_code)]

pub mod conflictresolver;
pub mod exportcontroller;
pub mod fileexchange;
pub mod host;
pub mod importcontroller;
pub mod importcsv;
pub mod importtexts;
pub mod ioselftest;
pub mod mstodoimport;
pub mod publishcontroller;
pub mod syncsetup;
pub mod syncviews;
pub mod testing;
pub mod tokenimport;

pub use conflictresolver::{
    ConflictDetails, ConflictEvent, ConflictKind, ConflictResolver, ConflictSummary,
    ConflictSyncHost, MergeViewHunk, merge_hunks_for_view, pick_merge_base,
};
pub use exportcontroller::{
    ExportController, ExportEvent, ExportFormatInfo, ExportSelection, ExportState, ExportSummary,
    select_export_files,
};
pub use fileexchange::{
    DISK_ARCHIVE_BYTES, DocumentEntry, DocumentProvider, FileGatherer, GatherEvent, GatherLimits,
    LocalDocumentProvider, display_name_of, file_system_path_of, is_document_url,
    is_skipped_folder, url_from_user_input, write_to_local_url,
};
pub use host::{
    ExportPlatformHost, FuzzyMatch, FuzzyRanked, IoSettingsHost, PickCollector, PickedFile,
    PlatformKind, PrintOutcome, WebPictureHost, WorkspaceHost, data_size_text,
    format_date_time_minutes, format_iso_date, fuzzy_match, fuzzy_rank_list, local_file_url,
    parse_iso_date,
};
pub use importcontroller::{
    ImportController, ImportEvent, ImportPreview, ImportReport, ImportState, ImportWriteFailure,
    ImporterCard, PreviewFileRow, append_imported_journal, clean_target_folder,
    default_import_folder, imported_kind, staging_dir_exists,
};
pub use importcsv::{
    CsvChoice, CsvColumnDraft, CsvColumnMappingView, CsvFileMappingView, CsvFileTab,
    CsvMappingView, CsvOptionValue, CsvOptionsDraft, CsvPreviewRowView, build_csv_mapping_view,
    csv_body_choices, csv_encoding_choices, csv_separator_choices, csv_title_choices,
    csv_type_choices, pending_csv_attachments,
};
pub use importtexts::{ImporterInfo, importer_info};
pub use ioselftest::{IoSelfTest, SelfTestCheck, SelfTestReport, SelfTestStage};
pub use mstodoimport::{
    DownloadedImport, MsService, MsTodoEvent, MsTodoImport, MsTodoState, MsTodoTimer,
    MsTodoTimerSource, OneNoteNotebookItem, hand_over_download,
};
pub use publishcontroller::{
    PublishConflictRow, PublishController, PublishEvent, PublishItemRow, PublishKindInfo,
    PublishLeftOutRow, PublishPlanCounts, PublishPlanFileRow, PublishPlanView, PublishRoute,
    PublishState, PublishTagRow, PublishTargetFields, PublishTargetRow,
};
pub use syncsetup::{
    ConnectionTestResult, IntervalOption, NextcloudSetup, NextcloudSetupEvent, SyncthingSetup,
    SyncthingSetupEvent, describe_connection_error, is_unencrypted_url, merge_stignore,
    nextcloud_security_url, same_nextcloud_account, stignore_state, validate_server_folder,
    validate_server_url, validate_user_name,
};
pub use syncviews::{
    FolderPickerItem, IoLists, SyncHistoryHost, SyncRunCounts, SyncRunDetails, SyncRunEvent,
    SyncRunInfo,
};
pub use tokenimport::{
    AirtableBaseItem, AirtableTableItem, ImportAttachments, ImportAttachmentsEvent,
    ImportAttachmentsState, TokenImport, TokenImportEvent, TokenImportState, TokenService,
};
