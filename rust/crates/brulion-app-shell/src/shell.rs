//! Unified stateful [`AppShell`] orchestrating `brulion-vault`, `brulion-index`,
//! `brulion-markdown`, `brulion-notebook`, `brulion-reminders`, `brulion-backup`, `brulion-io`,
//! `brulion-extensions`, and `brulion-app-ui` behind a single typed JSON-RPC & event contract.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;

use brulion_crypto::SecureBytes;
use brulion_dates::{
    Now, UiLocale, Weekday, clock_time, iso_date, parse_iso_date, parse_natural_date, weekday_of,
};
use brulion_encryption::{Plaintext, fragments, meld};
use brulion_extensions::appapi::ThemeLayer;
use brulion_extensions::blockedit::plain_words;
use brulion_extensions::notebookhost::{NotebookHost, Options as HostOptions};
use brulion_host::Clock;
use brulion_index::VaultIndex;
use brulion_index::resolve::{TargetForm, clean_target, is_page_target};
use brulion_markdown::{
    Block, BlockKind, ENCRYPTED_NOTE_EXTENSION, TaskStatus, find_encrypted_fragments, find_tags,
    is_encrypted_note_path, is_valid_encrypted_hint, journal_date_from_path, parse_note,
    resolve_note_mode, set_note_mode_key, set_task_status,
};
use brulion_notebook::{
    CaptureKind, DayNote, LoaderStats, PathProblemKind, Relocation, WorkerPool, append_block,
    build_capture_line, build_index, capture_kind_name, create_folder, create_page, day_note,
    delete_path, dialect_config, encrypted_note_stem, encrypted_page_at, move_path, new_page_path,
    parse_item_ref, planned_page, rename_folder, rename_page, resolve as resolve_item_ref,
    resolve_encrypted_page_link,
};
use brulion_reminders::ScheduledNotification;
use brulion_text::fold_key;
use brulion_util::paths;
use brulion_vault::config::{CHATS_FOLDER, VaultConfig, is_chat_data_file};
use brulion_vault::{
    ChangeSource, HistoryPolicy, Replaced, TRASH_FOLDER, Vault, VaultClock, VaultFs,
};
use brulion_wasm_plugins::{
    WasmEngine, WasmLimits, WasmPlugin, is_wasm_plugin_folder, is_wasm_plugin_page,
};
use jiff::tz::TimeZone;
use serde::de::DeserializeOwned;
use serde_json::Value as JsonValue;

use crate::agent_threads::{THREAD_FILE_LIMIT, ThreadBase, ThreadFile, merge_thread};
use crate::attachment_search::{ATTACHMENT_CACHE_FOLDER, AttachmentTextSearch};
use crate::device_state::{
    DeviceStateConfig, adopt_notebook_state, remove_state_of_deleted_notebook,
    resolve_device_state_dir, state_of_notebook_to_delete, store_files_of_notebook,
};
use crate::device_store::{self, DeviceStoreSaves, ParkedStores, PersistOutcome, SaveTrigger};
use crate::docs_vault::{
    DEFAULT_DOCS_BASE_DIR, docs_notebook_folder_for, docs_vault_path, docs_welcome_page_for,
    embedded_guide_pages, is_docs_vault_path, sync_docs_vault,
};
use crate::editor::PageEditorSession;
use crate::editor_extras::{
    DrawingBases, VimSession, add_page_comment, delete_page_comment, follow_comment_rename,
    import_excalidraw_drawing, list_drawings, list_page_comments, list_theme_pages,
    load_theme_page_layer, opens_as_drawing, parse_date_phrase, read_drawing_scene,
    resolve_page_comment, save_drawing_scene,
};
use crate::ext_overlay::{ExtensionRuntimeState, one_line_label};
use crate::ext_registry::{
    builtin_extension_title, canonical_extension_id, extension_disabled_error,
    filter_layout_for_extensions, is_extension_enabled_for_vault, required_extension_for_command,
    required_extension_for_rpc, set_extension_enabled_state,
};
use crate::extensions_m9b::{
    ExtensionApproval, SavedSource, approvals_can_be_written, record_device_approval,
    verify_extension_approval,
};
use crate::external_changes::{self, ExternalChange, ExternalChangesApplied, FullReloadReason};
use crate::gym::{
    build_gym_summary, log_gym_set, log_gym_weight, start_gym_plan, toggle_gym_exercise,
};
use crate::gym_catalog::search_gym_exercises;
use crate::index_cache::{
    IndexCacheConfig, IndexCacheState, IndexCacheStep, index_cache_path, load_index,
};
use crate::lifecycle::{
    LifecycleContext, VaultStatsCache, build_history_list, build_periodic_list,
    build_stats_summary, build_templates_list, build_trash_list, cleanup_scan_result,
    create_page_from_template_with_vars, delete_trash_permanently, empty_vault_trash,
    load_verified_snapshot, open_periodic_note, read_history_snapshot, restore_from_trash,
    save_template_from_page, scan_vault_cleanup, trash_cleanup_paths,
};
use crate::methods::{RpcMethod, rpc_method};
use crate::obsidian_features::{
    build_enhanced_graph_data, convert_vault_format, create_unique_note_path, delete_snippet,
    evaluate_base_request, expand_template_for_insert_with_vars, extract_selection_in_vault,
    link_unlinked_mention, list_bases, list_bookmarks, list_hotkeys, list_snippets,
    list_vault_properties, list_workspaces, manage_vault_properties, merge_pages_in_vault,
    pick_random_page, reset_all_hotkeys, restore_vault_backup, restore_vault_backup_from_file,
    run_notebook_search, save_base_cells, save_base_or_row_edit, save_base64_attachment,
    save_bookmarks, save_graph_config, save_snippet, save_workspace, set_hotkey, toggle_snippet,
};
use crate::open_notes::{OpenNotes, WRITE_ATTEMPTS};
use crate::planning::{
    PlanningContext, add_task_item, build_calendar_range, build_journal_list, build_tasks_list,
    build_tasks_time_summary, delete_task_query, list_saved_task_queries, next_upcoming_reminder,
    save_task_query, toggle_task_item, update_task_item,
};
use crate::protocol::{
    AgentApprovalDecisionKind, AgentMessage, AgentMessageRole, AgentMode, AgentPlanStepStatus,
    AgentThread, AgentThreadState, AgentsDeleteParams, AgentsDeleteResult, AgentsForkParams,
    AgentsListResult, AgentsRecordTurnParams, AgentsRenameParams, AgentsSendParams,
    AgentsSendResult, AppSettingsSnapshot, AppearanceParams, AttachmentsListParams,
    BackupIntervalKind, BackupsCreateResult, BackupsDeleteParams, BackupsListResult,
    BackupsRestoreFromFileParams, BackupsRestoreParams, BackupsRunScheduledResult,
    BackupsSaveConfigParams, BasesEvaluateParams, BasesSaveCellsParams, BasesSaveParams,
    BookmarksSaveParams, BootstrapResult, CalendarRangeParams, CanvasFileChange, CanvasReadParams,
    CanvasSaveParams, CleanupTrashParams, CleanupTrashResult, CodeProjectSummary, CommandRunResult,
    CommandsListParams, CommandsRunParams, CommentsAddParams, CommentsDeleteParams,
    CommentsResolveParams, ConflictResolutionChoice, ConflictsResolveParams,
    ConflictsResolveResult, DatesParseParams, DestinationKind, DrawingImportExcalidrawParams,
    DrawingReadParams, DrawingSaveParams, EditorBlocksParams, EditorCommand, EditorCommandParams,
    EditorHeadingsParams, EditorInputRuleParams, EditorOpenParams, EditorPasteHtmlParams,
    EditorStateResult, EncryptionDecryptInlineParams, EncryptionDecryptInlineResult,
    EncryptionDecryptNoteParams, EncryptionEncryptInlineParams, EncryptionEncryptInlineResult,
    EncryptionEncryptNoteParams, EncryptionLockNoteParams, EncryptionLockNoteResult,
    EncryptionNoteTransformResult, EncryptionStatusResult, EncryptionUnlockNoteParams,
    EncryptionUnlockNoteResult, ExtensionAppOverlayDto, ExtensionIdParams,
    ExtensionSaveSourceParams, ExtensionsListResult, ExtensionsRunCommandParams,
    ExtensionsRunCommandResult, ExtensionsToggleParams, ExtensionsToggleResult,
    FlashcardReviewParams, FlashcardsFitParams, FlashcardsSaveOcclusionParams,
    FlashcardsSaveOcclusionResult, FlashcardsSaveSettingsParams, FlashcardsUndoParams,
    FlashcardsUndoResult, FolderCreateParams, FolderCreateResult, FolderDeleteParams,
    FolderDeleteResult, FolderMoveParams, FolderRelocateResult, FolderRenameParams,
    FormatConvertParams, GraphDataParams, GraphSaveConfigParams, GymExercisesParams,
    GymLogSetParams, GymLogWeightParams, GymStartPlanParams, GymSummaryParams,
    GymToggleExerciseParams, HabitLogState, HabitsCreateParams, HabitsDeleteParams,
    HabitsLogParams, HabitsToggleParams, HabitsUpdateParams, HistorySnapshotParams,
    HotkeysSetParams, IoAnalyzeCsvParams, IoExportPageParams, IoExportPlanParams,
    IoImportFilesParams, JournalCaptureParams, JournalDayContextParams, JournalDayPageParams,
    JournalDayPageResult, JournalListParams, LinkedDevice, LockActivityParams, LockConfigureParams,
    LockLockResult, LockStatus, LockUnlockParams, LockUnlockResult, MAX_ALARM_RING_MINUTES,
    MAX_SIDEBAR_WIDTH, MAX_SNOOZE_MINUTES, MIN_ALARM_RING_MINUTES, MIN_SIDEBAR_WIDTH,
    MIN_SNOOZE_MINUTES, MediaModelActionParams, NavigateTarget, NoteMode, NotificationItem,
    NotificationKind, NotificationsListResult, NotificationsMarkAllReadResult, PageAppendParams,
    PageAppendResult, PageAppendSeparator, PageAppendUndo, PageCreateParams,
    PageCreateUniqueParams, PageDeletePropertyParams, PageDeleteResult, PageDetail,
    PageExtractParams, PageExtractResult, PageFollowLinkParams, PageFollowLinkResult, PageIdParams,
    PageLinkMentionParams, PageMergeParams, PageMergeResult, PageMoveParams, PageOutlineResult,
    PagePropertiesResult, PageQrParams, PageQrResult, PageRandomParams, PageRenameParams,
    PageRichBlocksResult, PageSaveAttachmentParams, PageSetPropertyParams,
    PageToggleFavoriteResult, PageUnappendResult, PageWriteParams, PagesBulkActionKind,
    PagesBulkActionParams, PagesBulkActionResult, PagesListMetaParams, PeriodicListParams,
    PeriodicOpenParams, PeriodicOpenResult, PlatformKind, ProjectsListResult,
    PropertiesManageParams, QrEncodeParams, QrReceiveParams, QuickCaptureResult, RecentVault,
    RemindersDismissMissedParams, RemindersDismissMissedResult, RemindersSnoozeParams,
    RemindersSnoozeResult, ReplaceApplyParams, ReplacePreviewParams, ReplaceUndoParams,
    ResolvedOpenRef, RpcError, SearchDeleteParams, SearchQueryParams, SearchSaveParams,
    SettingsSetParams, ShellEvent, SnippetsDeleteParams, SnippetsSaveParams, SnippetsToggleParams,
    SpellCheckBatchParams, SpellCheckParams, SpellSetConfigParams, SpellSuggestParams,
    SpellWordParams, StatsSummaryParams, StatsSummaryResult, SyncStateKind, SyncStatus,
    TabIdParams, TabItem, TableExportCsvParams, TableMutateParams, TableMutateResult,
    TabsOpenParams, TabsPinParams, TabsState, TagsBlocksParams, TagsRenameParams, TagsRenameResult,
    TasksAddParams, TasksDeleteQueryParams, TasksListParams, TasksSaveQueryParams,
    TasksTimeSummaryParams, TasksToggleParams, TasksUpdateParams, TemplateCreatePageParams,
    TemplateCreatePageResult, TemplateSaveFromPageParams, TemplateSaveFromPageResult,
    TemplatesInsertParams, ThemeGetCssVariablesParams, ThemeMode, ThemeResponse, ThemesApplyParams,
    ThemesApplyResult, ToastTone, TrashDeleteResult, TrashEmptyResult, TrashPathParams,
    TrashRestoreResult, UiDensity, UiLanguage, UiLayoutPatch, UpcomingReminder, VaultChangeReason,
    VaultCloseResult, VaultConfigPatch, VaultCreateParams, VaultDeleteParams, VaultDeleteResult,
    VaultDocsResult, VaultOpenDocsParams, VaultOpenParams, VaultStatus, VimFeedParams,
    VimResetParams, WidgetsApplyInboxParams, WidgetsSnapshotParams, WorkspacesSaveParams,
    WritingDiffParams, WritingRunParams, normalize_background_check_minutes,
};
use crate::rich_blocks::{RichBlocksContext, compute_page_rich_blocks};
use crate::security::{
    Expired, Moment, SecurityState, UnlockedNoteEntry, localized_encryption_failure,
    note_display_title, note_locked_error, password_required_message, read_encrypted_note_hint,
    strip_encrypted_extension,
};
use crate::settings_parity_m7::{
    builtin_override_rel_path, get_extension_source, get_ui_layout, get_vault_config,
    list_customized_builtins, media_model_action, media_models_status,
    normalize_background_lock_minutes, normalize_editor_font_size, normalize_editor_line_spacing,
    normalize_editor_width, normalize_encryption_key_timeout_minutes, normalize_interface_scale,
    normalize_ocr_formats, reset_ui_layout, restore_builtin_extension,
    restore_vault_prefs_on_mount, sanitize_font_name, save_extension_source, set_ui_layout,
    set_vault_config,
};
use crate::store_file::{
    StoreFile, read_store, understand_store, with_newest, write_store, written,
};
use crate::study::{
    HabitOfPage, build_flashcards_due_at, build_flashcards_stats_at, build_habits_summary,
    create_habit, delete_habit, fit_flashcards_fsrs, get_flashcards_settings, habit_of_page,
    keep_habit_days_of, log_habit, note_with_occlusion_masks, own_habit_days_of,
    rename_habit_of_page, review_flashcard_with_undo, save_flashcards_settings, toggle_habit,
    undo_flashcard_review_with_overlay, update_habit, utc_offset_ms,
};
use crate::theme::{
    build_theme_response, compute_css_variables_full, normalize_dark_surface,
    normalize_light_surface, theme_changed_event,
};
use crate::tracking_fs::TrackingFs;
use crate::unwritten::{UnwrittenNotes, on_disk};
use crate::vault_ops::{
    ViewContext, build_backlinks, build_locked_encrypted_page_detail, build_page_detail,
    build_tree_with_options, build_unlocked_encrypted_page_detail, check_property_base,
    check_set_property, delete_property_in_content, folder_meta_for_path, resolve_create_folder,
    resolve_folder_path, save_favorite, set_property_in_content, sync_vault_events_with_stats,
    validate_relative_folder_input, vault_display_name,
};
use crate::views::{
    BackupCreateContext, build_commands_list, build_extensions_list, build_io_export_plan,
    build_io_formats, build_tags_list, builtin_commands, create_vault_backup, delete_vault_backup,
    effective_backups_folder, list_vault_backups, run_scheduled_vault_backup, update_backup_config,
};
use crate::widgets_bridge::{
    apply_widget_inbox, build_widget_snapshot, normalize_android_bg_minutes,
    normalize_android_share_mode,
};
use crate::workspace_tools::{
    MAX_REPLACE_UNDO_BYTES, NotificationFeedContext, ReplaceUndo, apply_replace,
    build_notifications_list, conflict_copies, conflict_original, detect_encrypted_vault,
    list_attachments, list_canvas_documents, list_conflicts, preview_replace, read_canvas_document,
    resolve_conflict, save_canvas_document, undo_replace,
};

/// Host-supplied configuration for constructing an [`AppShell`].
#[derive(Clone)]
pub struct ShellConfig {
    pub platform: PlatformKind,
    pub language: UiLanguage,
    pub vault_path: Option<String>,
    pub backups_folder: Option<String>,
    /// Base directory under which localized offline documentation notebooks are stored
    /// (OS app-data directory on Tauri desktop/Android; defaults to `"/brulion-docs"` in WASM).
    pub docs_base_dir: Option<String>,
    /// Previously known recent user notebooks restored from host state (e.g. `shell-state.json`).
    pub recent_vaults: Vec<RecentVault>,
    pub time_zone: TimeZone,
    pub projects: Vec<CodeProjectSummary>,
    pub lock_enabled: bool,
    pub lock_passphrase: Option<String>,
    pub auto_lock_minutes: u32,
    /// Directories searched for real Hunspell `.aff`/`.dic` dictionaries on desktop hosts.
    /// Empty on WASM, Android, and deterministic unit tests.
    pub spell_dictionary_dirs: Vec<String>,
    /// Persisted explicit user choice for app spell checking (`None` = auto default: enabled
    /// only when a real dictionary exists for at least one configured language).
    pub spell_enabled: Option<bool>,
    /// Persisted explicit spelling languages (`None` = default from UI language).
    pub spell_languages: Option<Vec<String>>,
    /// Keep the index cache of each notebook in its device state folder
    /// (`<device state>/index-cache.bin`): an open then parses only the notes that changed since
    /// the cache was written, and the host drives the writes off the RPC path
    /// ([`AppShell::index_cache_step`], [`AppShell::save_index_cache`]). `None` (the default)
    /// keeps none and reads none: the browser build and tests.
    pub index_cache: Option<IndexCacheConfig>,
    /// The threads that read, decode and parse the notes when a notebook opens
    /// (`brulion_notebook::IndexLoader`, docs/PERFORMANCE.md "Cold start on worker threads"):
    /// the open waits for them (`IndexLoader::finish`) while this thread merges what they
    /// prepared, and the full-text documents they prepare are adopted with the notes, so
    /// [`AppShell::warm_search_index`] has nothing left. The default has none: everything runs
    /// on the thread that opens the notebook (the browser build, tests).
    pub index_load_workers: WorkerPool,
    /// The host's data folder for the device state of its notebooks (version history, the local
    /// store, the App Lock's file, the index cache): `<app data>/vaults/<vault id>`, the folder
    /// `brulion-cli` uses for the same notebook, so the two share it. A notebook's own
    /// `.brulion/state` — where earlier versions kept it — is moved there when the notebook is
    /// opened. `None` (the default) keeps the state in that `.brulion/state`: the browser build,
    /// whose notebook lives in memory, and tests.
    pub device_state: Option<DeviceStateConfig>,
}

impl fmt::Debug for ShellConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ShellConfig")
            .field("platform", &self.platform)
            .field("language", &self.language)
            .field("vault_path", &self.vault_path)
            .field("backups_folder", &self.backups_folder)
            .field("docs_base_dir", &self.docs_base_dir)
            .field("recent_vaults", &self.recent_vaults.len())
            .field("projects", &self.projects.len())
            .field("lock_enabled", &self.lock_enabled)
            .field(
                "lock_passphrase",
                &self.lock_passphrase.as_ref().map(|_| "[REDACTED]"),
            )
            .field("auto_lock_minutes", &self.auto_lock_minutes)
            .field("spell_dictionary_dirs", &self.spell_dictionary_dirs.len())
            .field("spell_enabled", &self.spell_enabled)
            .field("spell_languages", &self.spell_languages)
            .field("index_cache", &self.index_cache)
            .field("index_load_workers", &self.index_load_workers)
            .field("device_state", &self.device_state)
            .finish()
    }
}

impl Default for ShellConfig {
    fn default() -> Self {
        Self {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: None,
            backups_folder: None,
            docs_base_dir: None,
            recent_vaults: Vec::new(),
            time_zone: TimeZone::UTC,
            projects: Vec::new(),
            lock_enabled: true,
            lock_passphrase: None,
            auto_lock_minutes: 15,
            spell_dictionary_dirs: Vec::new(),
            spell_enabled: None,
            spell_languages: None,
            index_cache: None,
            index_load_workers: WorkerPool::default(),
            device_state: None,
        }
    }
}

/// A WASM extension whose command is to run, and what its compiled module is cached by.
struct CommandPlugin {
    plugin: WasmPlugin,
    hash: String,
}

/// The built-in extension `id` as its compiled plugin; `None` when this build carries none.
fn builtin_command_plugin(id: &str, title: &str) -> Option<Result<CommandPlugin, String>> {
    let mut plugin = brulion_wasm_plugins::builtin_wasm_plugin(id)?;
    let hash = crate::ext_overlay::builtin_module_hash(id, &plugin);
    plugin.name = title.to_owned();
    if plugin.data.is_empty() {
        plugin.data = brulion_extensions::builtin::builtin_extension(id).data;
    }
    Some(Ok(CommandPlugin { plugin, hash }))
}

/// Bridges `brulion_host::Clock` to `brulion_vault::VaultClock` with an explicit time zone.
struct HostVaultClock {
    clock: Arc<dyn Clock>,
    time_zone: TimeZone,
}

impl VaultClock for HostVaultClock {
    fn now_ms(&self) -> i64 {
        self.clock.now_utc_ms()
    }

    fn time_zone(&self) -> TimeZone {
        self.time_zone.clone()
    }
}

/// A zone for the log: its IANA name, else its offset now (an unnamed POSIX or fixed zone).
fn zone_label(zone: &TimeZone, now: jiff::Timestamp) -> String {
    match zone.iana_name() {
        Some(name) => name.to_owned(),
        None => format!("unnamed {}", zone.to_offset(now)),
    }
}

struct OpenVault {
    vault: Vault,
    index: VaultIndex,
    stats_cache: VaultStatsCache,
    name: String,
    favorites: HashSet<String>,
    /// How the index was loaded when the notebook was opened (or last reloaded).
    index_load: LoaderStats,
    /// The keeper of the notebook's index cache file (`ShellConfig::index_cache`).
    index_cache: Option<IndexCacheState>,
    /// The vault reported that a sync or another program changed an agents' thread
    /// (`.brulion/chats/`, `AI/`): the threads are read again once the request is done
    /// (`AppShell::follow_changed_agent_threads`).
    threads_changed: bool,
    /// The full-text index of the notebook's attachments, made by the first search that looks
    /// at them (`crate::attachment_search`).
    attachments: Option<AttachmentTextSearch>,
    /// The saves of the vault's device store (`crate::device_store`).
    store_saves: DeviceStoreSaves,
}

/// Where the cache of the attachments' text of `vault` is kept: a folder of its device state
/// folder — `None` when that folder is in the notebook itself (its own `.brulion/state`), where
/// the cache must not go: it is then kept in memory.
fn attachment_cache_dir(vault: &Vault) -> Option<String> {
    let state = vault.device_state_path().trim_end_matches('/');
    let notebook = format!("{}/", vault.root_path().trim_end_matches('/'));
    (!state.is_empty() && !format!("{state}/").starts_with(&notebook))
        .then(|| format!("{state}/{ATTACHMENT_CACHE_FOLDER}"))
}

impl OpenVault {
    fn sync_events(&mut self) {
        if sync_vault_events_with_stats(&mut self.vault, &mut self.index, &mut self.stats_cache) {
            self.threads_changed = true;
        }
    }

    /// [`Self::sync_events`] after the notes `paths` were deleted or given other names.
    fn sync_notes_gone(&mut self, fs: &dyn VaultFs, paths: &[String]) {
        own_habit_days_of(fs, &mut self.vault, &self.index, paths);
        self.sync_events();
    }
}

/// Pure-Rust unified application shell shared by Tauri v2 (`src-tauri`) and WebAssembly
/// (`brulion-wasm`). All file access goes through [`VaultFs`] and all wall-clock queries go
/// through [`Clock`].
pub struct AppShell {
    fs_tracker: Arc<TrackingFs>,
    fs: Arc<dyn VaultFs>,
    clock: Arc<dyn Clock>,
    platform: PlatformKind,
    time_zone: TimeZone,
    backups_folder: Option<String>,
    docs_base_dir: String,
    previous_user_vault: Option<String>,
    settings: AppSettingsSnapshot,
    open: Option<OpenVault>,
    /// What the stores of notebooks loaded again or closed could not write (`crate::device_store`).
    parked_stores: ParkedStores,
    recent_vaults: Vec<RecentVault>,
    sessions: HashMap<String, PageEditorSession>,
    /// What the journal days without a note start with (`crate::unwritten`).
    unwritten: UnwrittenNotes,
    /// What `replace.undo` puts back; kept over a reload of the same notebook.
    replace_undo: Option<ReplaceUndo>,
    /// How many bytes of notes `replace_undo` may hold ([`MAX_REPLACE_UNDO_BYTES`]).
    replace_undo_limit: usize,
    /// Of every notebook opened: a board keeps its work over a switch.
    drawing_bases: DrawingBases,
    tabs: Vec<TabItem>,
    active_tab_id: String,
    recent_command_ids: Vec<String>,
    sync_status: SyncStatus,
    /// The files the conflict copies counted last belong to.
    conflict_originals: HashSet<String>,
    agent_threads: Vec<AgentThread>,
    /// Each thread's file in `.brulion/chats/` and what it held when last read or written, by
    /// the thread's id (`crate::agent_threads`).
    agent_thread_files: HashMap<String, ThreadFile>,
    linked_devices: Vec<LinkedDevice>,
    extension_enabled: HashMap<String, bool>,
    ext_runtime: ExtensionRuntimeState,
    projects: Vec<CodeProjectSummary>,
    security: SecurityState,
    vim_session: VimSession,
    /// Mirrors `VimSession`'s internal encrypted-text flag so lock handlers can also clear an
    /// active Ex/search command line (which `brulion_vim::Engine::forget_text` leaves behind).
    vim_holds_encrypted_text: bool,
    /// Whether `vim_session` currently has an active Ex/search command line (`:`, `/`, `?`).
    vim_command_line_active: bool,
    spell: crate::spell_writing::SpellState,
    active_theme_path: Option<String>,
    ext_question_serial: u64,
    /// The command of a WASM extension that waits for an answer; the next one takes its place.
    ext_waiting_command: Option<crate::ext_command::PendingCommand>,
    active_theme_layer: Option<ThemeLayer>,
    runtime_notifications: Vec<NotificationItem>,
    read_notification_ids: HashSet<String>,
    events: Vec<ShellEvent>,
    id_counter: u64,
    state_revision: u64,
    index_cache: Option<IndexCacheConfig>,
    index_load_workers: WorkerPool,
    device_state: Option<DeviceStateConfig>,
    /// Cumulative number of `brulion_stats::count_markdown` invocations performed by
    /// `stats.summary` across the shell's lifetime (used by tests/diagnostics to verify
    /// incremental vault statistics never recount unchanged notes).
    stats_markdown_count_calls: u64,
}

/// Where a ref that names a day and no place in it leads: today is the top of the journal, any
/// other day is shown as its page — what the day starts with when it has no note yet
/// (`crate::unwritten`).
fn day_without_place(
    index: &VaultIndex,
    path: String,
    date_iso: String,
    is_today: bool,
) -> ResolvedOpenRef {
    let (view, title) = if is_today {
        ("journal", date_iso.clone())
    } else {
        let title = index
            .note(&path)
            .map(|n| n.title.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| note_display_title(&path));
        ("page", title)
    };
    ResolvedOpenRef {
        view: view.to_string(),
        path,
        title,
        date: Some(date_iso),
        line: None,
        block_id: None,
        heading: None,
    }
}

/// The byte range `encryption.encryptInline` replaces in `content`, from the caller's UTF-16
/// `start`/`end`: `None` when neither is given (the fragment is appended). A half-given, inverted
/// or out-of-bounds range, or an offset inside a surrogate pair, is `invalid_params`; a range whose
/// text is not exactly `params.text` (stale text, wrong offsets) is a `conflict`, so nothing
/// unrelated is overwritten and the intended plaintext is never left behind unencrypted.
fn inline_encryption_range(
    content: &str,
    params: &EncryptionEncryptInlineParams,
) -> Result<Option<(usize, usize)>, RpcError> {
    let (start, end) = match (params.start, params.end) {
        (None, None) => return Ok(None),
        (Some(start), Some(end)) => (start, end),
        _ => {
            return Err(RpcError::invalid_params(
                "Give both start and end of the text to encrypt, or neither",
            ));
        }
    };
    if start > end {
        return Err(RpcError::invalid_params(format!(
            "The range to encrypt is inverted: start {start} is after end {end}"
        )));
    }
    let start_byte = exact_utf16_to_byte_offset(content, start).ok_or_else(|| {
        RpcError::invalid_params(format!(
            "start {start} is not a character position in the note"
        ))
    })?;
    let end_byte = exact_utf16_to_byte_offset(content, end).ok_or_else(|| {
        RpcError::invalid_params(format!("end {end} is not a character position in the note"))
    })?;
    if content[start_byte..end_byte] != *params.text {
        return Err(RpcError::page_conflict(
            &params.page_id,
            content,
            "The note's text in the given range is not the text to encrypt; nothing was written",
        ));
    }
    Ok(Some((start_byte, end_byte)))
}

/// The UTF-8 byte offset of the UTF-16 offset `utf16`, or `None` past the end of `text` or between
/// the two halves of a surrogate pair.
fn exact_utf16_to_byte_offset(text: &str, utf16: usize) -> Option<usize> {
    let mut units = 0;
    for (byte, ch) in text.char_indices() {
        if units == utf16 {
            return Some(byte);
        }
        units += ch.len_utf16();
        if units > utf16 {
            return None;
        }
    }
    (units == utf16).then_some(text.len())
}

/// The language's tag, as plugins and `brulion-tr`'s catalog take it: `pl`, `en` or `de`.
fn ui_language_tag(language: UiLanguage) -> &'static str {
    match language {
        UiLanguage::Pl => "pl",
        UiLanguage::En => "en",
        UiLanguage::De => "de",
    }
}

impl fmt::Debug for AppShell {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppShell")
            .field("platform", &self.platform)
            .field("language", &self.settings.language)
            .field("vault_open", &self.open.is_some())
            .field("tabs", &self.tabs.len())
            .field("pending_events", &self.events.len())
            .finish_non_exhaustive()
    }
}

/// Where the reminder of a fired notification stands now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FoundReminder {
    /// 0-based line of the reminder token.
    line: usize,
    /// 0-based first line of the task the reminder belongs to (`None`: not on a task).
    task_line: Option<usize>,
}

/// Finds again, in the current `content` of its note, the reminder a fired `notification` stands
/// for. The notification remembers the line it had when it fired, but notes change before the
/// user taps "Done" or "Snooze" (typing, sync, quick capture, an agent): a line added above makes
/// the remembered line hold a neighbour.
///
/// A reminder is the one when the notification id — a hash of the note's path, the time and the
/// block text, exactly as the scheduler made it — comes out the same, and (a recurring series
/// has many times) a one-off reminder is at the notification's time. Of several such reminders
/// the one still on the remembered line wins, else the nearest one; two equally near are
/// ambiguous. `None`: no such reminder (the task was deleted, rewritten or moved), so nothing
/// may be changed.
fn locate_fired_reminder(
    path: &str,
    content: &str,
    config: &brulion_markdown::VaultConfig,
    time_zone: &TimeZone,
    notification: &ScheduledNotification,
) -> Option<FoundReminder> {
    let note = brulion_markdown::parse::parse_note(path, content, config, time_zone);
    let at = &notification.at;
    let mut found: Vec<FoundReminder> = Vec::new();
    for (i, block) in note.blocks.iter().enumerate() {
        for r in &block.reminders {
            // The text the scheduler hashed: a bare "- ⏰" bullet belongs to its parent item.
            let mut text = r.text.clone();
            let mut task = block.task.clone();
            let mut b = i;
            while task.is_none() && text.trim().is_empty() {
                let current = &note.blocks[b];
                let Some(p) = current.parent else { break };
                if current.kind != BlockKind::ListItem || p >= b {
                    break;
                }
                let parent = &note.blocks[p];
                if parent.kind != BlockKind::ListItem {
                    break;
                }
                text = parent.text.to_string();
                task = parent.task.clone();
                b = p;
            }
            if brulion_reminders::notification_id(path, at, &text, time_zone) != notification.id {
                continue;
            }
            let at_time =
                r.at.time
                    .is_none_or(|t| t.hour() == at.hour() && t.minute() == at.minute());
            if r.recurrence.is_empty() && !(r.at.date == at.date() && at_time) {
                continue;
            }
            found.push(FoundReminder {
                line: r.line,
                task_line: task.map(|t| t.line),
            });
        }
    }
    if let Some(same) = found.iter().find(|f| f.line == notification.line) {
        return Some(*same);
    }
    let distance = |f: &FoundReminder| f.line.abs_diff(notification.line);
    found.sort_by_key(distance);
    match found.as_slice() {
        [] => None,
        [only] => Some(*only),
        [first, second, ..] => (distance(first) < distance(second)).then_some(*first),
    }
}

impl AppShell {
    /// Construct a new [`AppShell`] operating exclusively through `fs` and `clock`.
    /// If `config.vault_path` is set and points to an existing directory in `fs`, it is opened
    /// immediately (discarding initial startup events so callers receive a clean queue).
    pub fn new(fs: Arc<dyn VaultFs>, clock: Arc<dyn Clock>, config: ShellConfig) -> Self {
        let settings = AppSettingsSnapshot {
            language: config.language,
            ..AppSettingsSnapshot::default()
        };
        let default_tab = default_journal_tab(config.language);
        let active_tab_id = default_tab.id.clone();
        let mono_now = i64::try_from(clock.monotonic_ms()).unwrap_or(i64::MAX);
        let mut security = SecurityState::new(
            mono_now,
            config.lock_enabled,
            config.lock_passphrase.as_deref(),
            config.auto_lock_minutes,
        );
        // (Nothing is open yet: only the time set, which the default settings carry too.)
        let started = Moment {
            mono: mono_now,
            wall: clock.now_utc_ms(),
        };
        let _ =
            security.set_secrets_timeout_minutes(settings.encryption_key_timeout_minutes, started);

        let docs_base_dir = config
            .docs_base_dir
            .as_deref()
            .and_then(|raw| clean_root_path(raw).ok())
            .unwrap_or_else(|| DEFAULT_DOCS_BASE_DIR.to_string());

        let spell_dirs: Vec<std::path::PathBuf> = config
            .spell_dictionary_dirs
            .iter()
            .filter(|d| !d.trim().is_empty())
            .map(std::path::PathBuf::from)
            .collect();
        let spell = crate::spell_writing::SpellState::from_config(
            &spell_dirs,
            config.language,
            config.spell_enabled,
            config.spell_languages,
        );

        let fs_tracker = Arc::new(TrackingFs::new(fs));
        let tracked_fs: Arc<dyn VaultFs> = Arc::clone(&fs_tracker) as Arc<dyn VaultFs>;

        let mut shell = Self {
            fs_tracker,
            fs: tracked_fs,
            clock,
            platform: config.platform,
            time_zone: config.time_zone,
            backups_folder: config.backups_folder,
            docs_base_dir,
            previous_user_vault: None,
            settings,
            open: None,
            parked_stores: ParkedStores::default(),
            recent_vaults: Vec::new(),
            sessions: HashMap::new(),
            unwritten: UnwrittenNotes::default(),
            replace_undo: None,
            replace_undo_limit: MAX_REPLACE_UNDO_BYTES,
            drawing_bases: DrawingBases::default(),
            tabs: vec![default_tab],
            active_tab_id,
            recent_command_ids: Vec::new(),
            conflict_originals: HashSet::new(),
            sync_status: SyncStatus {
                state: SyncStateKind::Local,
                last_synced_at: String::new(),
                conflict_count: 0,
                provider: "Local".to_string(),
            },
            agent_threads: Vec::new(),
            agent_thread_files: HashMap::new(),
            linked_devices: Vec::new(),
            extension_enabled: HashMap::new(),
            ext_runtime: ExtensionRuntimeState::new(),
            projects: config.projects,
            security,
            vim_session: VimSession::new(),
            vim_holds_encrypted_text: false,
            vim_command_line_active: false,
            spell,
            active_theme_path: None,
            ext_question_serial: 0,
            ext_waiting_command: None,
            active_theme_layer: None,
            runtime_notifications: Vec::new(),
            read_notification_ids: HashSet::new(),
            events: Vec::new(),
            id_counter: 1,
            state_revision: 0,
            index_cache: config.index_cache,
            index_load_workers: config.index_load_workers,
            device_state: config.device_state,
            stats_markdown_count_calls: 0,
        };

        shell.sync_translator();
        shell.set_recent_vaults(config.recent_vaults);

        if let Some(path) = config.vault_path.as_deref()
            && !path.trim().is_empty()
            && shell.open_vault(path).is_ok()
        {
            shell.events.clear();
        }
        shell
    }

    /// Sets `tr!`'s translator — one for the whole process — to the interface's language
    /// (`brulion-tr`'s built-in catalog; none for English), so the texts Rust makes outside this
    /// shell's own tables, on any thread (an import's errors and warnings), are in the language
    /// shown. Called when the shell starts, when its settings are restored and when
    /// `settings.set` changes the language; `app.bootstrap` and every notebook mounted (opened,
    /// switched to, created, loaded again) set it again, so a page that reloads or a notebook
    /// that changes never keeps a translator something else in the process left.
    fn sync_translator(&self) {
        brulion_tr::set_translator(brulion_tr::catalog_translator(ui_language_tag(
            self.settings.language,
        )));
    }

    /// Replace the shell's recent user notebooks list (sanitizing paths, deduplicating, and
    /// excluding built-in documentation vaults).
    pub fn set_recent_vaults(&mut self, vaults: Vec<RecentVault>) {
        let mut sanitized: Vec<RecentVault> = Vec::with_capacity(vaults.len().min(10));
        for mut entry in vaults {
            let Ok(clean) = clean_root_path(&entry.path) else {
                continue;
            };
            if is_docs_vault_path(&self.docs_base_dir, &clean) {
                continue;
            }
            if sanitized
                .iter()
                .any(|existing| same_root_path(&existing.path, &clean))
            {
                continue;
            }
            entry.path = clean;
            if entry.name.trim().is_empty() {
                entry.name = vault_display_name(&entry.path);
            }
            sanitized.push(entry);
            if sanitized.len() >= 10 {
                break;
            }
        }
        self.recent_vaults = sanitized;
    }

    /// Base directory under which localized offline documentation notebooks are stored.
    pub fn docs_base_dir(&self) -> &str {
        &self.docs_base_dir
    }

    /// True when the currently open vault is one of Brulion's built-in documentation notebooks.
    pub fn is_in_docs_vault(&self) -> bool {
        self.open
            .as_ref()
            .is_some_and(|open| is_docs_vault_path(&self.docs_base_dir, open.vault.root_path()))
    }

    /// Last opened user (non-documentation) vault path, used to return from documentation.
    pub fn previous_user_vault(&self) -> Option<&str> {
        self.previous_user_vault.as_deref()
    }

    /// Current list of recent user notebooks (excluding built-in documentation vaults).
    pub fn recent_vaults(&self) -> &[RecentVault] {
        &self.recent_vaults
    }

    /// Cumulative count of `brulion_stats::count_markdown` calls executed by `stats.summary`.
    pub fn stats_markdown_count_calls(&self) -> u64 {
        self.stats_markdown_count_calls
    }

    /// Number of compiled `wasmi` modules currently held in the extension runtime cache
    /// (diagnostic counter for cold-start tests verifying zero startup WASM compilation).
    pub fn compiled_wasm_module_count(&self) -> usize {
        self.ext_runtime.compiled_module_count()
    }

    /// Cumulative number of full-vault scans performed by `ExtensionRuntimeState::collect_overlay`
    /// (diagnostic counter for cold-start tests verifying cached overlay lookups).
    pub fn overlay_vault_scans(&self) -> u64 {
        self.ext_runtime.overlay_vault_scans()
    }

    /// Open an existing vault folder through `VaultFs` and build a live [`VaultIndex`].
    pub fn open_vault(&mut self, path: &str) -> Result<VaultStatus, RpcError> {
        let clean = clean_root_path(path)?;
        let is_dir = self.fs.metadata(&clean).is_some_and(|m| m.is_dir());
        if !is_dir {
            return Err(RpcError::vault_not_found(&clean));
        }
        let is_docs = is_docs_vault_path(&self.docs_base_dir, &clean);
        self.mount_vault(&clean, None, VaultChangeReason::Opened, !is_docs)
    }

    /// Follows what another program (a sync, an external editor) did to the open notebook's
    /// files, as a host's file watcher reports it, without loading the notebook again: only the
    /// paths named are compared with the disk — a changed file is read, a removed, renamed or new
    /// path has its folder listed (a new or renamed folder with everything in it) — and the
    /// index, the full-text index, the statistics, the personal dictionary, the agents' threads
    /// and the app lock follow what changed. Pages' editor sessions stay, each brought up to its
    /// file when next used, as after a reload. Emits [`ShellEvent::VaultChanged`]
    /// ([`VaultChangeReason::Pages`]) and [`ShellEvent::ExtensionsChanged`] as a reload does, and
    /// [`ShellEvent::SyncStatus`] when a sync's conflict copy, or the file one belongs to, is
    /// among what changed: a copy Syncthing wrote is announced without a sync of ours.
    ///
    /// The notebook is loaded again ([`Self::open_vault`]) when no path is named, when the
    /// notebook's settings or other app files in `.brulion/` changed, and when the vault cannot
    /// compare the paths with the disk; a batch of this device's state alone (`.brulion/state/`)
    /// changes nothing.
    pub fn apply_external_changes(
        &mut self,
        changes: &[ExternalChange],
    ) -> Result<ExternalChangesApplied, RpcError> {
        let (root, state_dir) = self
            .open
            .as_ref()
            .map(|open| {
                (
                    open.vault.root_path().to_string(),
                    open.vault.device_state_path().to_string(),
                )
            })
            .ok_or_else(RpcError::vault_not_open)?;
        let plan = external_changes::plan(changes);
        if let Some(reason) = plan.full_reload {
            self.open_vault(&root)?;
            return Ok(ExternalChangesApplied::Reloaded(reason));
        }
        if plan.paths.is_empty() && !plan.applock {
            return Ok(ExternalChangesApplied::Ignored);
        }

        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let prefix = if root.ends_with('/') {
            root.clone()
        } else {
            format!("{root}/")
        };
        for path in &plan.paths {
            open.vault
                .on_watcher_event(&format!("{prefix}{path}"), false);
        }
        open.vault.process_pending_events();
        let mut events = open.vault.take_events();
        // A file named as created or modified that the vault found at the size and time it knows
        // is read once more: another content behind an unchanged stat is reported by the vault's
        // next check (what a reload, which reads every note, would find).
        let changed = changed_paths(&events);
        let mut rechecked = false;
        for raw in &plan.content_checks {
            let path = paths::normalize(raw);
            if changed.contains(&path)
                || !brulion_index::reads_text(&path)
                || !brulion_vault::util::is_tracked(&path)
                || open.vault.stat(&path).is_none()
            {
                continue;
            }
            let absolute = open.vault.absolute_path(&path);
            let read = Vault::read_detached(open.vault.fs().as_ref(), &path, &absolute);
            open.vault.adopt_read(&read);
            rechecked = true;
        }
        if rechecked {
            open.vault.process_pending_events();
            events.extend(open.vault.take_events());
        }
        let reason = if !open.vault.scan_status().is_ok() {
            Some(FullReloadReason::ScanProblem)
        } else if events
            .iter()
            .any(|e| matches!(e, brulion_vault::VaultEvent::ConfigChanged))
        {
            // The settings note (or a file Obsidian's settings adoption depends on) changed.
            Some(FullReloadReason::NotebookSettings)
        } else {
            None
        };
        if let Some(reason) = reason {
            self.open_vault(&root)?;
            return Ok(ExternalChangesApplied::Reloaded(reason));
        }
        let mut touched = changed_paths(&events);
        for change in changes {
            for path in std::iter::once(&change.path).chain(&change.old_path) {
                touched.insert(paths::normalize(&path.replace('\\', "/")));
            }
        }
        // A conflict copy, or a file one of the known ones belongs to: what the list of conflicts
        // shows is another now.
        let conflicts_touched = touched.iter().any(|path| {
            self.conflict_originals.contains(path) || conflict_original(path).is_some()
        });
        open.stats_cache.note_vault_events(&events);
        let _ = brulion_notebook::follow_events(&mut open.vault, &mut open.index, events);
        if plan.dictionary {
            self.spell.reload_dictionary(&mut open.vault);
        }
        if plan.applock {
            let mono_now = self.mono_now();
            self.security
                .on_vault_mounted(self.fs.as_ref(), &state_dir, mono_now, true);
        }
        if plan.chats {
            let (disk_threads, files) = self.load_persisted_agent_threads(&root);
            self.merge_refreshed_agent_threads(disk_threads, files);
        }
        self.note_index_changes();
        let ext_rev = self.ext_runtime.bump_revision();
        self.emit(ShellEvent::VaultChanged {
            vault_path: root,
            reason: VaultChangeReason::Pages,
        });
        self.emit(ShellEvent::ExtensionsChanged { revision: ext_rev });
        // The conflict copies are counted — a walk over every file the vault knows — only when
        // the batch named one of them or a file one belongs to, not for every changed note.
        if conflicts_touched {
            self.emit_conflicts();
        }
        Ok(ExternalChangesApplied::Incremental)
    }

    /// Whether the notes at `paths` are on the disk as the shell holds them: nothing there is left
    /// for [`Self::apply_external_changes`] to follow. Reads the files and changes nothing.
    pub fn holds_notes_as_on_disk(&self, paths: &[String]) -> bool {
        let Some(open) = &self.open else {
            return false;
        };
        paths.iter().all(|path| {
            let there = Vault::read_detached(
                open.vault.fs().as_ref(),
                path,
                &open.vault.absolute_path(path),
            );
            open.index.content(path) == there.ok.then_some(there.text)
        })
    }

    /// Create a new vault directory at `path`, initialize `.brulion/config.json`, open it, and
    /// index its contents.
    pub fn create_vault(&mut self, name: &str, path: &str) -> Result<VaultStatus, RpcError> {
        let clean = clean_root_path(path)?;
        if is_docs_vault_path(&self.docs_base_dir, &clean) {
            return Err(RpcError::invalid_params(
                "Cannot create a user notebook at the documentation path",
            ));
        }
        // (A folder with something in it is a notebook that was there already, maybe one of the list.)
        let is_new = self.fs.metadata(&clean).is_none()
            || self.fs.read_dir(&clean).is_ok_and(|names| names.is_empty());
        let reason = if is_new {
            VaultChangeReason::Created
        } else {
            VaultChangeReason::Opened
        };
        if !self.fs.create_dir_all(&clean) {
            return Err(RpcError::io(format!("Cannot create vault folder: {clean}")));
        }
        let display_name = {
            let trimmed = name.trim();
            if trimmed.is_empty() {
                vault_display_name(&clean)
            } else {
                trimmed.to_string()
            }
        };
        let status = self.mount_vault(&clean, Some(display_name), reason, true)?;
        // (One that was there already has its own settings.)
        if is_new && let Some(open) = self.open.as_mut() {
            let _ = open.vault.save_config(&VaultConfig::default());
            open.sync_events();
        }
        Ok(status)
    }

    /// Remove a notebook from the recent list and, when `delete_files` is `true`, permanently
    /// remove its folder and contents through `VaultFs`.
    pub fn delete_vault(
        &mut self,
        path: &str,
        delete_files: bool,
    ) -> Result<VaultDeleteResult, RpcError> {
        let clean = clean_root_path(path)?;
        if is_docs_vault_path(&self.docs_base_dir, &clean) {
            return Err(RpcError::invalid_params(
                "Cannot delete the built-in documentation notebook",
            ));
        }

        let is_active = self
            .open
            .as_ref()
            .is_some_and(|open| same_root_path(open.vault.root_path(), &clean));
        let is_known_recent = self
            .recent_vaults
            .iter()
            .any(|v| same_root_path(&v.path, &clean));

        if delete_files {
            if is_dangerous_delete_root(&clean)
                || is_same_or_ancestor_path(&clean, &self.docs_base_dir)
            {
                return Err(RpcError::invalid_params(format!(
                    "Refusing to delete unsafe directory: {clean}"
                )));
            }
            if !is_active && !is_known_recent {
                return Err(RpcError::invalid_params(format!(
                    "Refusing to delete unknown notebook folder: {clean}"
                )));
            }
        }

        if is_active {
            let _ = self.close_vault();
        }

        self.recent_vaults
            .retain(|v| !same_root_path(&v.path, &clean));
        if self
            .previous_user_vault
            .as_deref()
            .is_some_and(|prev| same_root_path(prev, &clean))
        {
            self.previous_user_vault = None;
        }

        // Where its store can be, worked out while its folder is still there (its id).
        let store_files = if delete_files {
            store_files_of_notebook(self.fs.as_ref(), self.device_state.as_ref(), &clean)
        } else {
            Vec::new()
        };
        let mut files_deleted = false;
        if delete_files && self.fs.metadata(&clean).is_some_and(|m| m.is_dir()) {
            // The device state kept of it in the app's data goes with its files.
            let state_dir =
                state_of_notebook_to_delete(self.fs.as_ref(), self.device_state.as_ref(), &clean);
            if !self.fs.remove_dir_all(&clean) {
                return Err(RpcError::io(format!(
                    "Cannot delete notebook folder: {clean}"
                )));
            }
            if let Some(state_dir) = state_dir {
                remove_state_of_deleted_notebook(self.fs.as_ref(), &state_dir);
            }
            files_deleted = true;
        }
        if delete_files {
            // What its store could not write goes with it, before anything saves again (the
            // next notebook's open): it must not make its state folder anew.
            self.parked_stores.forget_notebook(|path| {
                same_root_path(path, &clean) || store_files.iter().any(|f| same_root_path(path, f))
            });
        }

        // (Before the next one is opened: the windows forget what they keep for this one.)
        self.emit(ShellEvent::VaultChanged {
            vault_path: clean.clone(),
            reason: if delete_files {
                VaultChangeReason::Deleted
            } else {
                VaultChangeReason::Removed
            },
        });
        if is_active {
            let next_path = self
                .recent_vaults
                .iter()
                .find(|v| self.fs.metadata(&v.path).is_some_and(|m| m.is_dir()))
                .map(|v| v.path.clone());
            if let Some(next) = next_path {
                let _ = self.open_vault(&next);
            }
        }

        Ok(VaultDeleteResult {
            deleted_path: clean,
            files_deleted,
            status: self.vault_status(),
        })
    }

    /// Open (and non-destructively update) the embedded offline Brulion Documentation notebook
    /// for `language` (defaults to current UI language). When `toggle` is `true` and the shell is
    /// already inside documentation, returns to the user's previous notebook instead.
    pub fn open_docs_vault(
        &mut self,
        toggle: bool,
        language: Option<UiLanguage>,
    ) -> Result<VaultDocsResult, RpcError> {
        if toggle && self.is_in_docs_vault() {
            let target = self
                .previous_user_vault
                .clone()
                .filter(|p| self.fs.metadata(p).is_some_and(|m| m.is_dir()))
                .or_else(|| {
                    self.recent_vaults
                        .iter()
                        .find(|v| self.fs.metadata(&v.path).is_some_and(|m| m.is_dir()))
                        .map(|v| v.path.clone())
                });
            if let Some(user_path) = target {
                let status = self.open_vault(&user_path)?;
                return Ok(VaultDocsResult {
                    is_docs_vault: false,
                    welcome_page_id: None,
                    previous_vault_path: None,
                    status,
                });
            }
            let _ = self.close_vault();
            return Ok(VaultDocsResult {
                is_docs_vault: false,
                welcome_page_id: None,
                previous_vault_path: None,
                status: self.vault_status(),
            });
        }

        if let Some(open) = &self.open {
            let current = open.vault.root_path().to_string();
            if !is_docs_vault_path(&self.docs_base_dir, &current) {
                self.previous_user_vault = Some(current);
            }
        }

        let target_lang = language.unwrap_or(self.settings.language);
        let docs_path = docs_vault_path(&self.docs_base_dir, target_lang);
        if !self.fs.create_dir_all(&docs_path) {
            return Err(RpcError::io(format!(
                "Cannot create documentation folder: {docs_path}"
            )));
        }

        let folder_name = docs_notebook_folder_for(target_lang).to_string();
        self.mount_vault(
            &docs_path,
            Some(folder_name),
            VaultChangeReason::Opened,
            false,
        )?;

        let pages = embedded_guide_pages(target_lang);
        if let Some(open) = self.open.as_mut() {
            let sync = sync_docs_vault(&mut open.vault, pages);
            if !sync.ok {
                return Err(RpcError::io(format!(
                    "Failed to update documentation pages in {docs_path}"
                )));
            }
            open.sync_events();
            open.index.flush_search();
        }

        let welcome_page = docs_welcome_page_for(target_lang);
        let welcome_page_id = self.open.as_mut().and_then(|open| {
            if open.vault.exists(welcome_page) {
                Some(welcome_page.to_string())
            } else {
                open.vault.markdown_files().first().map(|f| f.path.clone())
            }
        });

        Ok(VaultDocsResult {
            is_docs_vault: true,
            welcome_page_id,
            previous_vault_path: self.previous_user_vault.clone(),
            status: self.vault_status(),
        })
    }

    /// Close the currently open vault (if any), clearing in-memory index, editor sessions, and
    /// session encryption keyring.
    pub fn close_vault(&mut self) -> VaultCloseResult {
        // The notebook leaves: what its index cache has not saved yet is written now (the
        // snapshot here, the file on the host's thread when it lent one).
        let _ = self.save_index_cache();
        let _ = self.persist_device_store(SaveTrigger::Forced);
        if let Some(mut prev) = self.open.take() {
            // What it could not write is kept, for the notebook's next open and the host's saves.
            let saves = std::mem::take(&mut prev.store_saves);
            let root = prev.vault.root_path().to_string();
            self.parked_stores.park(prev.vault.store(), saves, &root);
            let prev_path = prev.vault.root_path().to_string();
            if !is_docs_vault_path(&self.docs_base_dir, &prev_path) {
                self.previous_user_vault = None;
            }
            self.sessions.clear();
            self.unwritten.clear();
            self.replace_undo = None;
            self.agent_threads.clear();
            self.agent_thread_files.clear();
            self.recent_command_ids.clear();
            self.vim_session = VimSession::new();
            self.vim_holds_encrypted_text = false;
            self.vim_command_line_active = false;
            self.ext_runtime.clear_vault_caches();
            self.runtime_notifications.clear();
            self.read_notification_ids.clear();
            let default_tab = default_journal_tab(self.settings.language);
            self.active_tab_id = default_tab.id.clone();
            self.tabs = vec![default_tab];
            let held = self.security.windows_hold_secrets();
            self.security.on_vault_closed();
            self.notebook_secrets_gone(held);
            self.spell.on_vault_closed();
            self.active_theme_path = None;
            self.active_theme_layer = None;
            self.refresh_conflict_count();
            self.sync_status.state = SyncStateKind::Local;
            self.emit(ShellEvent::VaultChanged {
                vault_path: prev_path,
                reason: VaultChangeReason::Closed,
            });
            VaultCloseResult { closed: true }
        } else {
            VaultCloseResult { closed: false }
        }
    }

    /// Monotonic revision counter covering BOTH filesystem mutations (via [`TrackingFs`]) AND
    /// in-memory shell settings/extension/spell overrides. Hosts (Browser WASM snapshot
    /// persistence, etc.) use this to know reliably whether any state changed without maintaining
    /// fragile RPC method allowlists.
    pub fn persistence_revision(&self) -> u64 {
        self.fs_tracker
            .revision()
            .saturating_add(self.state_revision)
    }

    /// Drain all absolute paths written, renamed, or deleted through this shell's [`VaultFs`]
    /// since the previous call (used by native file watchers to ignore self-originated writes
    /// structurally across every RPC method).
    pub fn drain_written_paths(&self) -> Vec<String> {
        self.fs_tracker.drain_written_paths()
    }

    /// Whether [`Self::drain_written_paths`] left paths out since the previous call of this: a
    /// request wrote more files than it keeps.
    pub fn take_written_paths_lost(&self) -> bool {
        self.fs_tracker.take_paths_lost()
    }

    /// Push or clear an external host extension overlay (for example declarative `brulion.app.*`
    /// contributions collected by the desktop Luau VM thread) and emit reactive events.
    pub fn set_host_extension_overlay(&mut self, overlay: Option<ExtensionAppOverlayDto>) {
        let rev = self.ext_runtime.set_host_overlay(overlay);
        self.emit(ShellEvent::ExtensionsChanged { revision: rev });
        self.emit_theme_changed();
    }

    /// [`Self::set_host_extension_overlay`] for a host that tells its overlay again and again: the
    /// same one as before changes nothing and emits nothing, so a window that asks the host on
    /// every `extensions.changed` does not go round in circles.
    pub fn update_host_extension_overlay(&mut self, overlay: Option<ExtensionAppOverlayDto>) {
        if !self.ext_runtime.has_host_overlay(overlay.as_ref()) {
            self.set_host_extension_overlay(overlay);
        }
    }

    fn bump_state_revision(&mut self) {
        self.state_revision = self.state_revision.wrapping_add(1);
    }

    fn current_extension_overlay(&mut self, dark: bool) -> ExtensionAppOverlayDto {
        if self.security.is_locked() {
            return ExtensionAppOverlayDto::default();
        }
        let fs = Arc::clone(&self.fs);
        let root_owned = self.open.as_ref().map(|o| o.vault.root_path().to_string());
        let lang = self.settings.language;
        match self.open.as_mut() {
            Some(open) => self.ext_runtime.collect_overlay(
                fs.as_ref(),
                root_owned.as_deref(),
                Some(&mut open.vault),
                Some(&open.index),
                &self.extension_enabled,
                lang,
                dark,
            ),
            None => self.ext_runtime.collect_overlay(
                fs.as_ref(),
                None,
                None,
                None,
                &self.extension_enabled,
                lang,
                dark,
            ),
        }
    }

    fn effective_theme_response(
        &mut self,
        query: Option<&ThemeGetCssVariablesParams>,
    ) -> ThemeResponse {
        let mut resp =
            build_theme_response(&self.settings, query, self.active_theme_layer.as_ref());
        let overlay = self.current_extension_overlay(resp.dark);
        for (k, v) in overlay.theme_vars {
            resp.css_vars.insert(k, v);
        }
        resp
    }

    fn emit_theme_changed(&mut self) {
        let mut event = theme_changed_event(&self.settings, self.active_theme_layer.as_ref());
        let overlay = self.current_extension_overlay(self.settings.dark);
        if let ShellEvent::ThemeChanged {
            ref mut css_vars, ..
        } = event
        {
            for (k, v) in overlay.theme_vars {
                css_vars.insert(k, v);
            }
        }
        self.emit(event);
    }

    /// Register a code project summary surfaced by `projects.list`.
    pub fn register_project(&mut self, project: CodeProjectSummary) {
        if let Some(existing) = self.projects.iter_mut().find(|p| p.id == project.id) {
            *existing = project;
        } else {
            self.projects.push(project);
        }
    }

    /// Configure (or clear) the shell's app-lock unlock secret (immediately hashed via
    /// PBKDF2-HMAC-SHA512; plaintext is never stored).
    pub fn set_lock_passphrase(&mut self, passphrase: Option<String>) {
        let mono_now = self.mono_now();
        self.security
            .set_in_memory_passphrase(passphrase.as_deref(), mono_now);
    }

    /// Current persisted application settings snapshot (for host schedulers and native adapters).
    pub fn settings_snapshot(&self) -> AppSettingsSnapshot {
        self.settings.clone()
    }

    /// Brings the settings a host saved back at the start (the desktop's and Android's
    /// `shell-state.json`, a browser snapshot), with the values checked as `settings.set` checks
    /// them and without its events. Also while the app is locked, unlike `settings.set`: these are
    /// the device's own, and without them the lock screen has another language and look, and the
    /// first setting changed after the unlock is saved with the defaults of all the others.
    ///
    /// # Errors
    /// The snapshot does not read as a patch of `settings.set`; nothing is changed then.
    pub fn restore_settings_snapshot(
        &mut self,
        settings: AppSettingsSnapshot,
    ) -> Result<(), RpcError> {
        let patch = serde_json::json!({ "patch": settings });
        let params = parse_params::<rpc_method::SettingsSet>("settings.set", patch)?;
        let before = self.events.len();
        self.settings_set(params);
        self.events.truncate(before);
        self.relocalize_tabs();
        Ok(())
    }

    /// Locks the open notebook as a start of the app does, when it has a PIN. For a host that put
    /// the notebook's files in place of others at the same path and opened it (the browser's
    /// snapshot after each load of the page): `open_vault` takes that for a refresh, which leaves
    /// the lock as it was — open —, and loading the page again would get past the PIN.
    pub fn lock_restored_notebook(&mut self) {
        let Some(state_dir) = self.device_state_dir().map(str::to_owned) else {
            return;
        };
        let mono_now = self.mono_now();
        let held = self.security.windows_hold_secrets();
        self.security
            .on_vault_mounted(self.fs.as_ref(), &state_dir, mono_now, false);
        self.notebook_secrets_gone(held);
        self.drop_encrypted_sessions();
        self.drop_texts_behind_lock();
    }

    /// Reads the open notebook's personal dictionary (`.brulion/dictionary.txt`) again, after
    /// something other than `spell.*` replaced it in place (a restored backup); a refresh of the
    /// whole notebook (`open_vault` after a sync or an external change) reads it anyway. Returns
    /// whether its words changed.
    pub fn reload_spell_dictionary(&mut self) -> bool {
        match self.open.as_mut() {
            Some(open) => self.spell.reload_dictionary(&mut open.vault),
            None => false,
        }
    }

    /// Explicit user spell-check toggle persisted by host adapters (`None` = auto default).
    pub fn spell_explicit_enabled(&self) -> Option<bool> {
        self.spell.explicit_enabled()
    }

    /// Explicit user spell-check languages persisted by host adapters (`None` = UI default).
    pub fn spell_explicit_languages(&self) -> Option<Vec<String>> {
        self.spell.explicit_languages()
    }

    /// Restore persisted explicit spell preferences (e.g. from a browser WASM snapshot).
    pub fn restore_spell_preferences(
        &mut self,
        enabled: Option<bool>,
        languages: Option<Vec<String>>,
    ) {
        self.spell.restore_preferences(enabled, languages);
    }

    /// Persisted per-extension enabled/disabled overrides (for browser WASM snapshots and native
    /// host adapters).
    pub fn extension_enabled_snapshot(&self) -> BTreeMap<String, bool> {
        self.extension_enabled
            .iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect()
    }

    /// Whether App Lock is engaged: nothing of the notebook may be read, run or changed.
    pub fn is_locked(&self) -> bool {
        self.security.is_locked()
    }

    /// Whether device-local rich link preview auto-loading is enabled.
    pub fn auto_load_link_previews(&self) -> bool {
        self.settings.auto_load_link_previews
    }

    /// Whether `page_id` refers to an encrypted `.mdenc` note that is currently locked.
    pub fn is_encrypted_note_locked(&self, page_id: &str) -> bool {
        if !is_encrypted_note_path(page_id) {
            return false;
        }
        match normalize_page_id(page_id) {
            Ok(norm) => self.security.unlocked_note(&norm).is_none(),
            Err(_) => true,
        }
    }

    /// Whether the extension `id` of `extensions.list` is switched on for the open notebook.
    pub fn is_extension_enabled(&self, id: &str) -> bool {
        is_extension_enabled_for_vault(
            &self.extension_enabled,
            self.open.as_ref().map(|o| o.vault.root_path()),
            id,
            self.open.as_ref().map(|o| &o.index),
        )
    }

    /// Restore persisted per-extension enabled/disabled overrides (e.g. from a browser WASM
    /// snapshot or native `shell-state.json`).
    pub fn restore_extension_enabled(&mut self, map: BTreeMap<String, bool>) {
        self.extension_enabled.clear();
        for (id, enabled) in map {
            let trimmed = id.trim();
            if !trimmed.is_empty() {
                self.extension_enabled.insert(trimmed.to_owned(), enabled);
            }
        }
    }

    /// Borrow the active vault's live [`VaultIndex`] (if a vault is open).
    pub fn active_index(&self) -> Option<&VaultIndex> {
        self.open.as_ref().map(|open| &open.index)
    }

    /// Builds full-text search documents of the open notebook for about `budget_ms` (at least
    /// one), the ones opening the notebook left for later. Returns `true` while some are left; a
    /// host calls it again a moment later, so the index is complete before the first search
    /// without holding up the start. Nothing to do (or no notebook open) returns `false`.
    pub fn warm_search_index(&mut self, budget_ms: u64) -> bool {
        let clock = Arc::clone(&self.clock);
        let Some(open) = self.open.as_mut() else {
            return false;
        };
        let deadline = clock.monotonic_ms().saturating_add(budget_ms);
        open.index
            .search_step(&mut || clock.monotonic_ms() >= deadline)
    }

    /// Releases idle spell-check dictionaries and shrinks empty transient buffers without touching
    /// the open vault, tabs, unsaved editor sessions, or unwritten journal drafts.
    ///
    /// Returns the number of compiled Hunspell dictionaries reverted to on-disk metadata.
    pub fn release_idle_memory(&mut self) -> usize {
        let unloaded = self.spell.release_memory();
        if self.events.is_empty() {
            self.events.shrink_to_fit();
        }
        unloaded
    }

    /// How the open notebook's index was loaded: how many notes came from the index cache and
    /// how many were parsed, and whether the cache (and its full-text section) was used.
    pub fn index_load_stats(&self) -> Option<&LoaderStats> {
        self.open.as_ref().map(|open| &open.index_load)
    }

    /// The open notebook's index cache file (`None` without `ShellConfig::index_cache` or
    /// without a notebook).
    pub fn index_cache_file(&self) -> Option<String> {
        let open = self.open.as_ref()?;
        open.index_cache.as_ref()?;
        Some(index_cache_path(open.vault.device_state_path()))
    }

    /// The open notebook's device state folder (version history, the local store, the App
    /// Lock's file, the index cache): `<app data>/vaults/<vault id>` with
    /// `ShellConfig::device_state`, else the notebook's own `.brulion/state`.
    pub fn device_state_dir(&self) -> Option<&str> {
        self.open
            .as_ref()
            .map(|open| open.vault.device_state_path())
    }

    /// One step of keeping the index cache file up to date, for the host to call from a thread
    /// of its own — never from an RPC: a save that is due starts (after an open that parsed
    /// notes; at the latest `IndexCacheConfig::max_dirty_ms` after the first change not saved
    /// yet), a slice of its snapshot is taken, the results of saves on the host's threads are
    /// collected. Each call holds the shell for a few milliseconds at most when the host lent
    /// threads for the encoding. The answer says when to call again and what was written.
    pub fn index_cache_step(&mut self) -> IndexCacheStep {
        let now = self.clock.monotonic_ms();
        let Some(open) = self.open.as_mut() else {
            return IndexCacheStep::default();
        };
        let Some(cache) = open.index_cache.as_mut() else {
            return IndexCacheStep::default();
        };
        cache.step(&mut open.vault, &mut open.index, now)
    }

    /// Writes what the index cache has not saved yet, now: the app goes to the background or
    /// ends, the notebook closes. Only the snapshot of the index is taken here when the host
    /// lent threads (it lets them finish before the process ends); without threads the file is
    /// written before this returns. A no-op when nothing changed since the last save.
    pub fn save_index_cache(&mut self) -> IndexCacheStep {
        let now = self.clock.monotonic_ms();
        let Some(open) = self.open.as_mut() else {
            return IndexCacheStep::default();
        };
        let Some(cache) = open.index_cache.as_mut() else {
            return IndexCacheStep::default();
        };
        cache.save_if_dirty(&mut open.vault, &mut open.index, now)
    }

    /// Writes the open notebook's device store (`<device state>/store.json`) now when it has
    /// changes not on the disk yet — those of a save that failed, or made outside a request
    /// ([`Self::handle_rpc`] saves what a request changed before it returns). For the host when
    /// the app goes to the background or ends, and now and then. `Ok(true)`: a file was written;
    /// `Ok(false)`: nothing was pending; `Err`: the save failed (reported to the user once, the
    /// changes kept for the next try).
    pub fn save_device_store(&mut self) -> Result<bool, String> {
        self.persist_device_store(SaveTrigger::Forced)
    }

    /// [`Self::save_device_store`] for a host's periodic step: a save that failed is tried
    /// again only once its retry delay has passed (`crate::device_store::RETRY_MS`).
    pub fn retry_device_store(&mut self) -> Result<bool, String> {
        self.persist_device_store(SaveTrigger::Request)
    }

    /// Saves the open notebook's store, and the changes kept of notebooks loaded again or
    /// closed while their saves failed; tells the user what the outcomes call for.
    fn persist_device_store(&mut self, trigger: SaveTrigger) -> Result<bool, String> {
        let now = self.clock.monotonic_ms();
        let mut outcomes = Vec::new();
        if let Some(open) = self.open.as_mut() {
            outcomes.push(open.store_saves.persist(open.vault.store(), now, trigger));
        }
        let open_outcome = outcomes.len();
        if !self.parked_stores.is_empty() {
            let parked_trigger = match trigger {
                SaveTrigger::Answer => SaveTrigger::Request,
                other => other,
            };
            outcomes.extend(self.parked_stores.persist(&self.fs, now, parked_trigger));
        }
        let mut result = Ok(false);
        for (i, out) in outcomes.into_iter().enumerate() {
            let outcome = self.report_device_store(out);
            if i < open_outcome {
                result = outcome;
            }
        }
        result
    }

    /// The toasts and log lines of one store's save.
    fn report_device_store(&mut self, out: PersistOutcome) -> Result<bool, String> {
        let language = self.settings.language;
        let mut toasts = Vec::new();
        if !out.warnings.is_empty() {
            for warning in &out.warnings {
                log::warn!("{warning}");
            }
            toasts.push((device_store::warning_message(language), ToastTone::Warning));
        }
        if let Some(error) = &out.report_failure {
            toasts.push((
                device_store::failure_message(language, error),
                ToastTone::Danger,
            ));
        }
        if out.recovered {
            log::info!("device store saved again");
            toasts.push((
                device_store::recovered_message(language),
                ToastTone::Success,
            ));
        }
        for (message, tone) in toasts {
            let id = self.next_id("toast");
            self.emit(ShellEvent::Toast {
                id,
                message,
                tone: Some(tone),
                action_label: None,
                action_command_id: None,
            });
        }
        match out.failed {
            Some(error) => {
                // A folder that cannot be written fails at every try: warned of once.
                if out.report_failure.is_some() {
                    log::warn!("device store not saved: {error}");
                } else {
                    log::debug!("device store still not saved: {error}");
                }
                Err(error)
            }
            None => Ok(out.saved),
        }
    }

    /// Normalized root path of the currently open vault (if any).
    pub fn active_vault_path(&self) -> Option<&str> {
        self.open.as_ref().map(|open| open.vault.root_path())
    }

    /// Local wall-clock time zone used by the shell and index.
    pub fn time_zone(&self) -> &TimeZone {
        &self.time_zone
    }

    /// Follows a change of the local time zone (a laptop that travelled, a changed system
    /// setting): the shell, the open notebook's index (whose zone reminders, journal days and
    /// task clocks are read in) and the vault's clock (trash stamps, History) take `zone`.
    /// Reminders are wall-clock times read through the index's zone when asked for, so they
    /// follow at once. Returns whether the zone changed; an equal zone (the same name and rules,
    /// unnamed POSIX and fixed-offset zones compared by their rules) changes nothing.
    ///
    /// Notes already indexed keep the `:LOGBOOK:` clock durations of the zone they were parsed
    /// in until they change; the index cache keeps the identity of that zone, so the next start
    /// in the new zone parses them again.
    pub fn set_time_zone(&mut self, zone: TimeZone) -> bool {
        if zone == self.time_zone {
            return false;
        }
        let now = jiff::Timestamp::from_millisecond(self.clock.now_utc_ms())
            .unwrap_or(jiff::Timestamp::UNIX_EPOCH);
        log::info!(
            "local time zone changed: {} -> {}",
            zone_label(&self.time_zone, now),
            zone_label(&zone, now)
        );
        self.time_zone = zone.clone();
        if let Some(open) = self.open.as_mut() {
            open.index.set_time_zone(zone.clone());
            open.vault.set_clock(Arc::new(HostVaultClock {
                clock: Arc::clone(&self.clock),
                time_zone: zone,
            }));
        }
        true
    }

    /// Active live/page theme override layer, if any.
    pub fn active_theme_layer(&self) -> Option<&ThemeLayer> {
        self.active_theme_layer.as_ref()
    }

    /// Replaces the live theme token override layer and emits [`ShellEvent::ThemeChanged`].
    pub fn set_live_theme_layer(&mut self, layer: Option<ThemeLayer>) -> ThemeResponse {
        self.active_theme_layer = layer;
        if self.active_theme_layer.is_none() {
            self.active_theme_path = None;
        }
        self.bump_state_revision();
        self.emit_theme_changed();
        self.effective_theme_response(None)
    }

    /// Quick-captures `text` into today's journal (turning a future/today natural date into a
    /// `📅` due task or `⏰` reminder via [`build_capture_line`]), updates the index and any open
    /// editor session, and emits [`ShellEvent::VaultChanged`].
    pub fn quick_capture(&mut self, text: &str) -> Result<QuickCaptureResult, RpcError> {
        if self.is_in_docs_vault() {
            return Err(RpcError::new(
                "refused",
                "Cannot capture into the documentation notebook",
            ));
        }
        // (Called by the host, too, and not only as a request, which locks what is over first.)
        self.expire_secrets();
        let ctx = self.planning_context();
        let today = ctx.now_local.date();
        let now = Now::new(ctx.now_local, ctx.tz.clone());
        let locale = ctx.language.to_dates_locale();

        let (result, vault_path, warning) = {
            let mut notes = self.open_notes()?;
            let week_start = weekday_of(i32::from(notes.vault.config().week_starts_on))
                .unwrap_or(Weekday::Monday);
            let capture = build_capture_line(text, Some(&now), week_start, locale);
            if capture.kind == CaptureKind::Empty {
                return Err(RpcError::invalid_params("capture requires non-empty text"));
            }
            let day = notes.change_day(today, &ctx, |_, existing| {
                // The 0-based line the block starts on.
                let line = if existing.trim().is_empty() {
                    0
                } else {
                    existing.trim_end_matches(['\r', '\n']).lines().count()
                };
                Ok((append_block(existing, &capture.block), line))
            })?;
            let (date_str, time_str, when_str) = match capture.when {
                Some(spec) => (
                    iso_date(spec.date),
                    spec.time.map(clock_time).unwrap_or_default(),
                    spec.to_string(),
                ),
                None => (iso_date(today), String::new(), String::new()),
            };
            let res = QuickCaptureResult {
                kind: capture_kind_name(capture.kind).to_string(),
                text: capture.text,
                date: date_str,
                time: time_str,
                when: when_str,
                line: day.made,
                path: day.path,
            };
            (res, notes.vault.root_path().to_string(), notes.warning)
        };

        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Journal,
        });
        self.warn(warning);
        Ok(result)
    }

    /// Changes the encrypted note `path` while it is unlocked here (`note_locked` otherwise): for a
    /// writer of the host that works on the files of the notebook at `vault_root` and has no key.
    pub fn change_encrypted_note(
        &mut self,
        vault_root: &str,
        path: &str,
        mut change: impl FnMut(&str) -> Result<String, RpcError>,
    ) -> Result<(), RpcError> {
        self.expire_secrets();
        let mut notes = self.open_notes()?;
        let vault_path = notes.vault.root_path().to_string();
        if !same_root_path(&vault_path, vault_root) {
            return Err(RpcError::other_vault());
        }
        if !is_encrypted_note_path(path) {
            return Err(RpcError::invalid_params(format!(
                "Not an encrypted note: {path}"
            )));
        }
        notes.change_note(path, |_, text| Ok((change(text)?, ())))?;
        let warning = notes.warning;
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });
        self.warn(warning);
        Ok(())
    }

    /// Resolves a CLI/IPC `open` reference (`ref`, default `"today"`, plus optional `line`,
    /// `block_id`, `heading`) against the currently open vault.
    pub fn resolve_open_ref(
        &mut self,
        raw_ref: &str,
        line: Option<i64>,
        block_id: Option<&str>,
        heading: Option<&str>,
    ) -> Result<ResolvedOpenRef, RpcError> {
        let now_local = self.clock.now_local();
        let today = now_local.date();
        let now = Now::new(now_local, self.time_zone.clone());
        let locale = match self.settings.language {
            UiLanguage::Pl => UiLocale::Polish,
            UiLanguage::En => UiLocale::English,
            UiLanguage::De => UiLocale::German,
        };
        let tz = self.time_zone.clone();

        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let trimmed_ref = raw_ref.trim();
        let effective = if trimmed_ref.is_empty() {
            "today"
        } else {
            trimmed_ref
        };
        let item = parse_item_ref(effective).ok_or_else(|| {
            RpcError::invalid_params(format!("Not a valid reference: {effective}"))
        })?;

        let explicit_block = block_id
            .map(|b| b.trim().trim_start_matches('^').to_string())
            .filter(|b| !b.is_empty());
        let explicit_heading = heading
            .map(|h| h.trim().to_string())
            .filter(|h| !h.is_empty());

        // Block-only ref: `^id` or `((id))` anywhere in the vault.
        if item.page.is_empty() {
            let lookup_id = explicit_block.as_deref().unwrap_or(item.block_id.as_str());
            let block = open
                .index
                .block_by_id(lookup_id)
                .ok_or_else(|| RpcError::not_found(format!("No block with id {lookup_id}")))?;
            let path = block.path.to_string();
            let title = open
                .index
                .note(&path)
                .map(|n| n.title.clone())
                .unwrap_or_else(|| paths::page_title(&path).to_string());
            let resolved_line = line.or_else(|| {
                open.index
                    .note(&path)
                    .and_then(|n| n.blocks.get(block.block))
                    .and_then(|b| i64::try_from(b.line).ok())
            });
            return Ok(ResolvedOpenRef {
                view: "page".to_string(),
                path,
                title,
                date: None,
                line: resolved_line,
                block_id: Some(lookup_id.to_string()),
                heading: explicit_heading,
            });
        }

        let has_place = line.is_some()
            || explicit_block.is_some()
            || explicit_heading.is_some()
            || item.has_line()
            || item.has_block();

        let page_name = item.page.trim();
        let dialect = dialect_config(open.vault.config());
        let resolve_place_for = |path: &str, vault: &mut Vault| -> (Option<i64>, Option<String>) {
            let final_block = explicit_block
                .clone()
                .or_else(|| item.has_block().then(|| item.block_id.clone()));
            let final_line = line.or_else(|| {
                if item.has_line() {
                    let content = vault.read_text(path).unwrap_or_default();
                    let resolved = resolve_item_ref(&content, &item, &dialect, &tz);
                    resolved
                        .line
                        .or(item.line)
                        .and_then(|l| i64::try_from(l).ok())
                } else {
                    None
                }
            });
            (final_line, final_block)
        };

        // 1. `"today"` or exact ISO date (`YYYY-MM-DD`).
        let direct_day = if page_name.eq_ignore_ascii_case("today") {
            Some(today)
        } else {
            parse_iso_date(page_name)
        };
        if let Some(day) = direct_day {
            let jpath = day_note(&mut open.vault, day).to_open().to_owned();
            let date_iso = iso_date(day);
            if has_place {
                let (final_line, final_block) = resolve_place_for(&jpath, &mut open.vault);
                let title = open
                    .index
                    .note(&jpath)
                    .map(|n| n.title.clone())
                    .unwrap_or_else(|| date_iso.clone());
                return Ok(ResolvedOpenRef {
                    view: "page".to_string(),
                    path: jpath,
                    title,
                    date: Some(date_iso),
                    line: final_line,
                    block_id: final_block,
                    heading: explicit_heading,
                });
            }
            return Ok(day_without_place(
                &open.index,
                jpath,
                date_iso,
                day == today,
            ));
        }

        // 2. Existing page via VaultIndex link resolution (exact path, with/without `.md`,
        //    basename, path suffix, frontmatter aliases), exact case-insensitive note title, or
        //    direct vault `.base` / `.canvas` / attachment file lookup.
        let (file_lookup_name, inline_pdf_page) = page_name
            .rsplit_once('#')
            .and_then(|(before, frag)| {
                let lower = frag.trim().to_ascii_lowercase();
                let rest = lower.strip_prefix("page=")?;
                (!rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
                    .then(|| (before.trim(), format!("page={rest}")))
            })
            .map_or((page_name, None), |(before, page)| (before, Some(page)));

        let found_path = open
            .index
            .resolve_link(file_lookup_name, "")
            .map(|p| p.to_string())
            .or_else(|| {
                let target_lower = file_lookup_name.to_lowercase();
                let mut matched: Option<String> = None;
                open.index.for_each_note(|p, note| {
                    if matched.is_none() && note.title.to_lowercase() == target_lower {
                        matched = Some(p.to_string());
                    }
                });
                matched
            })
            .or_else(|| {
                let raw_file = file_lookup_name
                    .split('#')
                    .next()
                    .unwrap_or(file_lookup_name)
                    .trim();
                let norm = paths::normalize(raw_file);
                let norm_lower = norm.to_ascii_lowercase();
                if norm_lower.is_empty() || norm_lower.ends_with(".md") || !norm_lower.contains('.')
                {
                    return None;
                }
                let files = open.vault.files();
                if let Some(exact) = files
                    .iter()
                    .find(|f| paths::normalize(&f.path).to_ascii_lowercase() == norm_lower)
                {
                    return Some(exact.path.clone());
                }
                let suffix = format!("/{norm_lower}");
                files
                    .iter()
                    .find(|f| {
                        let p_lower = paths::normalize(&f.path).to_ascii_lowercase();
                        p_lower.ends_with(&suffix)
                            || (!norm_lower.contains('/')
                                && paths::basename(&f.path).to_ascii_lowercase() == norm_lower)
                    })
                    .map(|f| f.path.clone())
            });
        if let Some(path) = found_path {
            let path_lower = path.to_ascii_lowercase();
            let title = open
                .index
                .note(&path)
                .map(|n| n.title.clone())
                .unwrap_or_else(|| {
                    let base = paths::basename(&path);
                    if path_lower.ends_with(".base") && base.len() > 5 {
                        base[..base.len() - 5].to_string()
                    } else if path_lower.ends_with(".canvas") && base.len() > 7 {
                        base[..base.len() - 7].to_string()
                    } else {
                        paths::page_title(&path).to_string()
                    }
                });
            let is_drawing = (path_lower.ends_with(".svg")
                || path_lower.ends_with(".excalidraw")
                || path_lower.ends_with(".excalidraw.md"))
                && opens_as_drawing(&mut open.vault, &path);
            let view = if path_lower.ends_with(".pdf") {
                "pdf"
            } else if is_drawing {
                "drawing"
            } else if paths::is_markdown(&path)
                || is_encrypted_note_path(&path)
                || path_lower.ends_with(".base")
                || path_lower.ends_with(".canvas")
            {
                "page"
            } else {
                "attachments"
            };
            let resolved_heading = if path_lower.ends_with(".pdf") {
                explicit_heading.or(inline_pdf_page)
            } else {
                explicit_heading
            };
            let journal_day = journal_date_from_path(&path, &dialect);
            let (final_line, final_block) = resolve_place_for(&path, &mut open.vault);
            return Ok(ResolvedOpenRef {
                view: view.to_string(),
                path,
                title,
                date: journal_day.map(iso_date),
                line: final_line,
                block_id: final_block,
                heading: resolved_heading,
            });
        }

        // 3. Natural-language date phrase covering the entire ref (e.g. "tomorrow", "jutro").
        let week_start =
            weekday_of(i32::from(open.vault.config().week_starts_on)).unwrap_or(Weekday::Monday);
        if let Some(found) = parse_natural_date(page_name, &now, week_start, locale) {
            let before = page_name.get(..found.start).unwrap_or("x");
            let after = page_name.get(found.end()..).unwrap_or("x");
            if before.trim().is_empty() && after.trim().is_empty() {
                let day = found.spec.date;
                let jpath = day_note(&mut open.vault, day).to_open().to_owned();
                let date_iso = iso_date(day);
                if has_place {
                    let (final_line, final_block) = resolve_place_for(&jpath, &mut open.vault);
                    return Ok(ResolvedOpenRef {
                        view: "page".to_string(),
                        path: jpath,
                        title: date_iso.clone(),
                        date: Some(date_iso),
                        line: final_line,
                        block_id: final_block,
                        heading: explicit_heading,
                    });
                }
                return Ok(day_without_place(
                    &open.index,
                    jpath,
                    date_iso,
                    day == today,
                ));
            }
        }

        Err(RpcError::not_found(format!(
            "No page matching `{page_name}`"
        )))
    }

    /// Compute the next upcoming reminder/alarm in the open vault (if any).
    pub fn current_upcoming_reminder(&mut self) -> Option<UpcomingReminder> {
        let ctx = self.planning_context();
        let open = self.open.as_mut()?;
        next_upcoming_reminder(&mut open.vault, &open.index, &mut self.sessions, &ctx)
    }

    /// Snooze the reminder at `line` (0-based) of vault-relative `path` by `minutes` from now
    /// (local wall-clock time, clamped to `1..=120`), persisting the pure Markdown edit, refreshing
    /// the index & any open editor session, and emitting [`ShellEvent::VaultChanged`].
    pub fn snooze_reminder_at(
        &mut self,
        path: &str,
        line: usize,
        minutes: i32,
    ) -> Result<bool, RpcError> {
        self.snooze_reminder_checked(path, line, minutes, None)
    }

    /// Snooze the reminder a fired `notification` stands for (its note, its line when it fired),
    /// as [`AppShell::snooze_reminder_at`] does — but only after finding that reminder again by
    /// the notification's identity ([`locate_fired_reminder`]): when lines were added or removed
    /// above it since it fired, its new line is used, and when it is gone (deleted, rewritten,
    /// moved to another time or already snoozed) nothing is written and `Ok(false)` is returned.
    pub fn snooze_reminder_for(
        &mut self,
        notification: &ScheduledNotification,
        minutes: i32,
    ) -> Result<bool, RpcError> {
        self.snooze_reminder_checked(
            &notification.path,
            notification.line,
            minutes,
            Some(notification),
        )
    }

    fn snooze_reminder_checked(
        &mut self,
        path: &str,
        line: usize,
        minutes: i32,
        fired: Option<&ScheduledNotification>,
    ) -> Result<bool, RpcError> {
        let norm = normalize_page_id(path)?;
        let clamped = minutes.clamp(MIN_SNOOZE_MINUTES, MAX_SNOOZE_MINUTES);
        let now_zoned = brulion_reminders::local(self.clock.now_local(), &self.time_zone)
            .ok_or_else(|| RpcError::internal("Cannot resolve local wall-clock time"))?;
        let new_at = now_zoned
            .checked_add(jiff::SignedDuration::from_secs(i64::from(clamped) * 60))
            .map_err(|e| RpcError::internal(format!("Cannot compute snoozed time: {e}")))?;
        let tz = self.time_zone.clone();

        let (changed, vault_path) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let content = read_utf8_for_edit(&mut open.vault, &norm)?;
            let line = match fired {
                None => Some(line),
                Some(n) => {
                    let config = dialect_config(open.vault.config());
                    locate_fired_reminder(&norm, &content, &config, &tz, n).map(|found| found.line)
                }
            };
            let updated = match line {
                Some(line) => brulion_reminders::snooze_reminder(&content, line, &new_at, &tz),
                None => content.clone(),
            };
            if updated == content {
                (false, open.vault.root_path().to_string())
            } else {
                if !open.vault.write_text(&norm, &updated, ChangeSource::User) {
                    return Err(RpcError::io(open.vault.error_string().to_string()));
                }
                open.sync_events();
                if let Some(session) = self.sessions.get_mut(&norm) {
                    session.sync_from_source(&updated);
                }
                (true, open.vault.root_path().to_string())
            }
        };

        if changed {
            self.emit(ShellEvent::VaultChanged {
                vault_path,
                reason: VaultChangeReason::Tasks,
            });
        }
        Ok(changed)
    }

    /// Mark the task at `task_line` (0-based) of vault-relative `path` done (recording `✅ day`,
    /// defaulting to local today), persisting the pure Markdown edit, refreshing the index & any
    /// open editor session, and emitting [`ShellEvent::VaultChanged`].
    pub fn complete_task_at(
        &mut self,
        path: &str,
        task_line: usize,
        day: Option<jiff::civil::Date>,
    ) -> Result<bool, RpcError> {
        self.complete_task_checked(path, task_line, day, None)
    }

    /// Mark done the task a fired `notification` belongs to, as [`AppShell::complete_task_at`]
    /// does — but only after finding its reminder again by the notification's identity
    /// ([`locate_fired_reminder`]): when lines were added or removed above the task since the
    /// reminder fired, the task's new line is used, and when it is gone (deleted, rewritten or
    /// moved to another time) nothing is written and `Ok(false)` is returned.
    pub fn complete_task_for_reminder(
        &mut self,
        notification: &ScheduledNotification,
        day: Option<jiff::civil::Date>,
    ) -> Result<bool, RpcError> {
        let line = notification.task_line.unwrap_or(notification.line);
        self.complete_task_checked(&notification.path, line, day, Some(notification))
    }

    fn complete_task_checked(
        &mut self,
        path: &str,
        task_line: usize,
        day: Option<jiff::civil::Date>,
        fired: Option<&ScheduledNotification>,
    ) -> Result<bool, RpcError> {
        let norm = normalize_page_id(path)?;
        let effective_day = day.unwrap_or_else(|| self.clock.now_local().date());

        let (changed, vault_path) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let content = read_utf8_for_edit(&mut open.vault, &norm)?;
            let task_line = match fired {
                None => Some(task_line),
                Some(n) => {
                    let config = dialect_config(open.vault.config());
                    locate_fired_reminder(&norm, &content, &config, &self.time_zone, n)
                        .map(|found| found.task_line.unwrap_or(found.line))
                }
            };
            let updated = match task_line {
                Some(line) => set_task_status(&content, line, TaskStatus::Done, effective_day),
                None => content.clone(),
            };
            if updated == content {
                (false, open.vault.root_path().to_string())
            } else {
                if !open.vault.write_text(&norm, &updated, ChangeSource::User) {
                    return Err(RpcError::io(open.vault.error_string().to_string()));
                }
                open.sync_events();
                if let Some(session) = self.sessions.get_mut(&norm) {
                    session.sync_from_source(&updated);
                }
                (true, open.vault.root_path().to_string())
            }
        };

        if changed {
            self.emit(ShellEvent::VaultChanged {
                vault_path,
                reason: VaultChangeReason::Tasks,
            });
        }
        Ok(changed)
    }

    /// Record a native runtime notification (such as a fired desktop reminder or alarm) in the
    /// in-app Notification Center feed.
    pub fn record_runtime_notification(
        &mut self,
        id: String,
        kind: NotificationKind,
        title: String,
        body: String,
        page_id: Option<String>,
    ) {
        let timestamp = format!(
            "{} {}",
            iso_date(self.clock.now_local().date()),
            clock_time(self.clock.now_local().time())
        );
        let target = page_id.map(|pid| NavigateTarget {
            destination: DestinationKind::Page,
            page_id: Some(pid),
            ..NavigateTarget::destination(DestinationKind::Page)
        });
        self.push_runtime_notification(NotificationItem {
            id,
            kind,
            title,
            body,
            timestamp,
            read: false,
            target,
        });
    }

    /// Drain all queued reactive [`ShellEvent`]s emitted since the previous call.
    pub fn drain_events(&mut self) -> Vec<ShellEvent> {
        std::mem::take(&mut self.events)
    }

    /// Dispatch a JSON-RPC request given a pre-parsed `serde_json::Value` payload.
    pub fn handle_rpc(&mut self, method: &str, params: JsonValue) -> Result<JsonValue, RpcError> {
        let was_locked = self.security.is_locked();
        let result = self
            .dispatch_rpc(method, params)
            .map_err(|err| self.without_locked_text(err));
        let locked = self.security.is_locked();
        if locked != was_locked {
            self.emit(ShellEvent::LockChanged { locked });
        }
        self.follow_changed_agent_threads();
        // The request wrote a file in conflict, or a conflict copy: the list shown is another.
        if self.fs_tracker.take_watched_changed() {
            self.emit_conflicts();
        }
        // The index cache learns that notes changed (one comparison; the write itself is the
        // host's, off this path): its save is due ten minutes after the first unsaved change.
        self.note_index_changes();
        // Whatever the request changed in the device store is on the disk before it is answered
        // (`crate::device_store`); a failed save is the store's, not the request's.
        let _ = self.persist_device_store(SaveTrigger::Request);
        result
    }

    fn note_index_changes(&mut self) {
        if let Some(open) = self.open.as_mut()
            && let Some(cache) = open.index_cache.as_mut()
        {
            cache.note_changes(&open.index, self.clock.monotonic_ms());
        }
    }

    /// Refuses `method` while the app is locked (unless it is one of the few a locked app
    /// answers) or when it belongs to a turned-off extension.
    fn check_rpc_allowed(&self, method: &str) -> Result<(), RpcError> {
        if self.security.is_locked() && !is_rpc_allowed_while_locked(method) {
            return Err(locked_error());
        }
        if let Some(ext_id) = required_extension_for_rpc(method) {
            let vault_root = self.open.as_ref().map(|o| o.vault.root_path());
            if !is_extension_enabled_for_vault(&self.extension_enabled, vault_root, ext_id, None) {
                return Err(extension_disabled_error(ext_id, self.settings.language));
            }
        }
        Ok(())
    }

    /// `spell.suggest` for a host that computes the corrections without holding the shell
    /// (Hunspell's search takes 150 ms or more a word, and every other request would wait):
    /// checks and parses the request like [`Self::handle_rpc`] and returns either the answer or a
    /// [`crate::SpellSuggestJob`] to run anywhere, whose corrections go to
    /// [`Self::finish_spell_suggest`].
    pub fn plan_spell_suggest(
        &mut self,
        params: JsonValue,
    ) -> Result<crate::SpellSuggestPlan, RpcError> {
        const METHOD: &str = "spell.suggest";
        self.expire_secrets();
        self.check_rpc_allowed(METHOD)?;
        let p: SpellSuggestParams = parse_params::<rpc_method::SpellSuggest>(METHOD, params)?;
        if self.open.is_none() {
            return Err(RpcError::vault_not_open());
        }
        self.spell.plan_suggest(&p)
    }

    /// The answer of a `spell.suggest` planned by [`Self::plan_spell_suggest`], with the
    /// corrections its job computed (remembered for the word unless the spelling setup changed
    /// meanwhile). Refused when the app was locked or the notebook closed while the job ran.
    pub fn finish_spell_suggest(
        &mut self,
        job: crate::SpellSuggestJob,
        suggestions: Vec<String>,
    ) -> Result<JsonValue, RpcError> {
        const METHOD: &str = "spell.suggest";
        self.expire_secrets();
        self.check_rpc_allowed(METHOD)?;
        if self.open.is_none() {
            return Err(RpcError::vault_not_open());
        }
        reply::<rpc_method::SpellSuggest>(METHOD, self.spell.finish_suggest(job, suggestions))
    }

    fn dispatch_rpc(&mut self, method: &str, params: JsonValue) -> Result<JsonValue, RpcError> {
        // (`lock.activity` first tells what was used.)
        let notes_just_locked = method != rpc_method::LockActivity::NAME && self.expire_secrets();
        self.check_rpc_allowed(method)?;
        match method {
            "app.bootstrap" => reply::<rpc_method::AppBootstrap>(method, self.bootstrap()),
            "theme.getCssVariables" => {
                let p: ThemeGetCssVariablesParams =
                    parse_optional_params::<rpc_method::ThemeGetCssVariables>(method, params)?;
                reply::<rpc_method::ThemeGetCssVariables>(
                    method,
                    self.effective_theme_response(Some(&p)),
                )
            }
            "theme.setAppearance" => {
                let p: AppearanceParams =
                    parse_optional_params::<rpc_method::ThemeSetAppearance>(method, params)?;
                reply::<rpc_method::ThemeSetAppearance>(method, self.set_appearance(&p))
            }
            "theme.resetLook" => reply::<rpc_method::ThemeResetLook>(method, self.reset_look()),
            "vault.open" => {
                let p: VaultOpenParams = parse_params::<rpc_method::VaultOpen>(method, params)?;
                reply::<rpc_method::VaultOpen>(method, self.open_vault(&p.path)?)
            }
            "vault.create" => {
                let p: VaultCreateParams = parse_params::<rpc_method::VaultCreate>(method, params)?;
                reply::<rpc_method::VaultCreate>(method, self.create_vault(&p.name, &p.path)?)
            }
            "vault.close" => reply::<rpc_method::VaultClose>(method, self.close_vault()),
            "vault.delete" => {
                let p: VaultDeleteParams = parse_params::<rpc_method::VaultDelete>(method, params)?;
                reply::<rpc_method::VaultDelete>(
                    method,
                    self.delete_vault(&p.path, p.delete_files)?,
                )
            }
            "vault.openDocs" => {
                let p: VaultOpenDocsParams =
                    parse_optional_params::<rpc_method::VaultOpenDocs>(method, params)?;
                reply::<rpc_method::VaultOpenDocs>(
                    method,
                    self.open_docs_vault(p.toggle, p.language)?,
                )
            }
            "vault.status" => reply::<rpc_method::VaultStatus>(method, self.vault_status()),
            "tree.list" => {
                let ctx = self.view_context();
                let show_all_file_types = self.settings.show_all_file_types;
                let open = self.require_vault()?;
                reply::<rpc_method::TreeList>(
                    method,
                    build_tree_with_options(
                        &open.vault,
                        &open.index,
                        &open.favorites,
                        &ctx,
                        show_all_file_types,
                    ),
                )
            }
            "folder.create" => {
                let p: FolderCreateParams =
                    parse_params::<rpc_method::FolderCreate>(method, params)?;
                reply::<rpc_method::FolderCreate>(method, self.folder_create(&p)?)
            }
            "folder.rename" => {
                let p: FolderRenameParams =
                    parse_params::<rpc_method::FolderRename>(method, params)?;
                reply::<rpc_method::FolderRename>(method, self.folder_rename(&p)?)
            }
            "folder.move" => {
                let p: FolderMoveParams = parse_params::<rpc_method::FolderMove>(method, params)?;
                reply::<rpc_method::FolderMove>(method, self.folder_move(&p)?)
            }
            "folder.delete" => {
                let p: FolderDeleteParams =
                    parse_params::<rpc_method::FolderDelete>(method, params)?;
                reply::<rpc_method::FolderDelete>(method, self.folder_delete(&p)?)
            }
            "journal.list" => {
                let p: JournalListParams =
                    parse_optional_params::<rpc_method::JournalList>(method, params)?;
                let ctx = self.planning_context();
                self.prime_unwritten_today(ctx.now_local.date());
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::JournalList>(
                    method,
                    build_journal_list(
                        &mut open.vault,
                        &open.index,
                        &mut self.sessions,
                        &mut self.unwritten,
                        &p,
                        &ctx,
                    )?,
                )
            }
            "journal.dayPage" => {
                let p: JournalDayPageParams =
                    parse_params::<rpc_method::JournalDayPage>(method, params)?;
                reply::<rpc_method::JournalDayPage>(method, self.journal_day_page(&p)?)
            }
            "page.read" => {
                let p: PageIdParams = parse_params::<rpc_method::PageRead>(method, params)?;
                reply::<rpc_method::PageRead>(method, self.page_read(&p.page_id)?)
            }
            "page.write" => {
                let p: PageWriteParams = parse_params::<rpc_method::PageWrite>(method, params)?;
                reply::<rpc_method::PageWrite>(method, self.page_write(&p)?)
            }
            "page.append" => {
                let p: PageAppendParams = parse_params::<rpc_method::PageAppend>(method, params)?;
                reply::<rpc_method::PageAppend>(method, self.page_append(&p)?)
            }
            "page.unappend" => {
                let p: PageAppendUndo = parse_params::<rpc_method::PageUnappend>(method, params)?;
                reply::<rpc_method::PageUnappend>(method, self.page_unappend(&p)?)
            }
            "page.create" => {
                let p: PageCreateParams =
                    parse_optional_params::<rpc_method::PageCreate>(method, params)?;
                reply::<rpc_method::PageCreate>(method, self.page_create(&p)?)
            }
            "page.followLink" => {
                let p: PageFollowLinkParams =
                    parse_params::<rpc_method::PageFollowLink>(method, params)?;
                reply::<rpc_method::PageFollowLink>(method, self.page_follow_link(&p)?)
            }
            "page.rename" => {
                let p: PageRenameParams = parse_params::<rpc_method::PageRename>(method, params)?;
                reply::<rpc_method::PageRename>(method, self.page_rename(&p)?)
            }
            "page.move" => {
                let p: PageMoveParams = parse_params::<rpc_method::PageMove>(method, params)?;
                reply::<rpc_method::PageMove>(method, self.page_move(&p)?)
            }
            "page.delete" => {
                let p: PageIdParams = parse_params::<rpc_method::PageDelete>(method, params)?;
                reply::<rpc_method::PageDelete>(method, self.page_delete(&p.page_id)?)
            }
            "page.backlinks" => {
                let p: PageIdParams = parse_params::<rpc_method::PageBacklinks>(method, params)?;
                reply::<rpc_method::PageBacklinks>(method, self.page_backlinks(&p.page_id)?)
            }
            "page.outline" => {
                let p: PageIdParams = parse_params::<rpc_method::PageOutline>(method, params)?;
                reply::<rpc_method::PageOutline>(method, self.page_outline(&p.page_id)?)
            }
            "page.richBlocks" => {
                let p: PageIdParams = parse_params::<rpc_method::PageRichBlocks>(method, params)?;
                reply::<rpc_method::PageRichBlocks>(method, self.page_rich_blocks(&p.page_id)?)
            }
            "page.toggleFavorite" => {
                let p: PageIdParams =
                    parse_params::<rpc_method::PageToggleFavorite>(method, params)?;
                reply::<rpc_method::PageToggleFavorite>(
                    method,
                    self.page_toggle_favorite(&p.page_id)?,
                )
            }
            "page.setProperty" => {
                let p: PageSetPropertyParams =
                    parse_params::<rpc_method::PageSetProperty>(method, params)?;
                reply::<rpc_method::PageSetProperty>(method, self.page_set_property(&p)?)
            }
            "page.deleteProperty" => {
                let p: PageDeletePropertyParams =
                    parse_params::<rpc_method::PageDeleteProperty>(method, params)?;
                reply::<rpc_method::PageDeleteProperty>(method, self.page_delete_property(&p)?)
            }
            "editor.open" => {
                let p: EditorOpenParams = parse_params::<rpc_method::EditorOpen>(method, params)?;
                reply::<rpc_method::EditorOpen>(method, self.editor_open(&p)?)
            }
            "editor.blocks" => {
                let p: PageIdParams = parse_params::<rpc_method::EditorBlocks>(method, params)?;
                reply::<rpc_method::EditorBlocks>(method, self.editor_blocks(&p.page_id)?)
            }
            "editor.command" => {
                let p: EditorCommandParams =
                    parse_params::<rpc_method::EditorCommand>(method, params)?;
                reply::<rpc_method::EditorCommand>(method, self.editor_command(&p)?)
            }
            "tasks.list" => {
                let p: TasksListParams =
                    parse_optional_params::<rpc_method::TasksList>(method, params)?;
                let now_local = self.clock.now_local();
                let today = now_local.date();
                let language = self.settings.language;
                let tz = self.time_zone.clone();
                let open = self.require_vault()?;
                reply::<rpc_method::TasksList>(
                    method,
                    build_tasks_list(&open.index, &p, today, language, Some((now_local, &tz))),
                )
            }
            "tasks.toggle" => {
                let p: TasksToggleParams = parse_params::<rpc_method::TasksToggle>(method, params)?;
                let ctx = self.planning_context();
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let vault_path = open.vault.root_path().to_string();
                let result = toggle_task_item(
                    &mut open.vault,
                    &mut open.index,
                    &mut self.sessions,
                    &p,
                    &ctx,
                )?;
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Tasks,
                });
                reply::<rpc_method::TasksToggle>(method, result)
            }
            "tasks.add" => {
                let p: TasksAddParams = parse_params::<rpc_method::TasksAdd>(method, params)?;
                let ctx = self.planning_context();
                let mut notes = self.open_notes()?;
                let vault_path = notes.vault.root_path().to_string();
                let result = add_task_item(&mut notes, &p, &ctx)?;
                let warning = notes.warning;
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Tasks,
                });
                self.warn(warning);
                reply::<rpc_method::TasksAdd>(method, result)
            }
            "tasks.update" => {
                let p: TasksUpdateParams = parse_params::<rpc_method::TasksUpdate>(method, params)?;
                let ctx = self.planning_context();
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let vault_path = open.vault.root_path().to_string();
                let result = update_task_item(
                    &mut open.vault,
                    &mut open.index,
                    &mut self.sessions,
                    &p,
                    &ctx,
                )?;
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Tasks,
                });
                reply::<rpc_method::TasksUpdate>(method, result)
            }
            "tasks.timeSummary" => {
                let p: TasksTimeSummaryParams =
                    parse_optional_params::<rpc_method::TasksTimeSummary>(method, params)?;
                let ctx = self.planning_context();
                let open = self.require_vault()?;
                reply::<rpc_method::TasksTimeSummary>(
                    method,
                    build_tasks_time_summary(&open.index, &p, &ctx),
                )
            }
            "tasks.savedQueries" => {
                let open = self.require_vault()?;
                reply::<rpc_method::TasksSavedQueries>(method, list_saved_task_queries(&open.vault))
            }
            "tasks.saveQuery" => {
                let p: TasksSaveQueryParams =
                    parse_params::<rpc_method::TasksSaveQuery>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::TasksSaveQuery>(method, save_task_query(&mut open.vault, &p)?)
            }
            "tasks.deleteQuery" => {
                let p: TasksDeleteQueryParams =
                    parse_params::<rpc_method::TasksDeleteQuery>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::TasksDeleteQuery>(
                    method,
                    delete_task_query(&mut open.vault, &p)?,
                )
            }
            "calendar.range" => {
                let p: CalendarRangeParams =
                    parse_params::<rpc_method::CalendarRange>(method, params)?;
                let today = self.clock.now_local().date();
                let open = self.require_vault()?;
                reply::<rpc_method::CalendarRange>(
                    method,
                    build_calendar_range(&open.index, &p, today)?,
                )
            }
            "search.query" => {
                let p: SearchQueryParams = parse_params::<rpc_method::SearchQuery>(method, params)?;
                let language = self.settings.language;
                let fs = Arc::clone(&self.fs);
                let clock = Arc::clone(&self.clock);
                let has_data_folder = self.device_state.is_some();
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::SearchQuery>(
                    method,
                    run_notebook_search(
                        &mut open.vault,
                        &open.index,
                        &mut open.attachments,
                        |vault| {
                            let cache_dir = has_data_folder
                                .then(|| attachment_cache_dir(vault))
                                .flatten();
                            AttachmentTextSearch::new(fs, clock, vault, cache_dir)
                        },
                        &p,
                        language,
                    )?,
                )
            }
            "tags.list" => {
                let open = self.require_vault()?;
                reply::<rpc_method::TagsList>(method, build_tags_list(&open.index))
            }
            "graph.data" => {
                let p: GraphDataParams =
                    parse_optional_params::<rpc_method::GraphData>(method, params)?;
                let today = self.clock.now_local().date();
                let fs = Arc::clone(&self.fs);
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::GraphData>(
                    method,
                    build_enhanced_graph_data(fs.as_ref(), &mut open.vault, &open.index, &p, today),
                )
            }
            "commands.list" => {
                let p: CommandsListParams =
                    parse_optional_params::<rpc_method::CommandsList>(method, params)?;
                let vault_root = self.open.as_ref().map(|o| o.vault.root_path());
                reply::<rpc_method::CommandsList>(
                    method,
                    build_commands_list(
                        &self.settings,
                        p.query.as_deref(),
                        &self.recent_command_ids,
                        self.is_in_docs_vault(),
                        &self.extension_enabled,
                        vault_root,
                        self.platform,
                    ),
                )
            }
            "commands.run" => {
                let p: CommandsRunParams = parse_params::<rpc_method::CommandsRun>(method, params)?;
                reply::<rpc_method::CommandsRun>(method, self.run_command(&p)?)
            }
            "tabs.state" => reply::<rpc_method::TabsState>(method, self.tabs_state()),
            "tabs.open" => {
                let p: TabsOpenParams = parse_params::<rpc_method::TabsOpen>(method, params)?;
                reply::<rpc_method::TabsOpen>(method, self.tabs_open(p))
            }
            "tabs.close" => {
                let p: TabIdParams = parse_params::<rpc_method::TabsClose>(method, params)?;
                reply::<rpc_method::TabsClose>(method, self.tabs_close(&p.tab_id))
            }
            "tabs.select" => {
                let p: TabIdParams = parse_params::<rpc_method::TabsSelect>(method, params)?;
                reply::<rpc_method::TabsSelect>(method, self.tabs_select(&p.tab_id))
            }
            "sync.status" => reply::<rpc_method::SyncStatus>(method, self.current_sync_status()),
            "sync.trigger" => reply::<rpc_method::SyncTrigger>(method, self.trigger_sync()),
            "agents.list" => reply::<rpc_method::AgentsList>(method, self.agents_list()),
            "agents.send" => {
                let p: AgentsSendParams =
                    parse_optional_params::<rpc_method::AgentsSend>(method, params)?;
                reply::<rpc_method::AgentsSend>(method, self.agents_send(p))
            }
            "agents.fork" => {
                let p: AgentsForkParams = parse_params::<rpc_method::AgentsFork>(method, params)?;
                reply::<rpc_method::AgentsFork>(method, self.agents_fork(p)?)
            }
            "agents.rename" => {
                let p: AgentsRenameParams =
                    parse_params::<rpc_method::AgentsRename>(method, params)?;
                reply::<rpc_method::AgentsRename>(method, self.agents_rename(p)?)
            }
            "agents.delete" => {
                let p: AgentsDeleteParams =
                    parse_params::<rpc_method::AgentsDelete>(method, params)?;
                reply::<rpc_method::AgentsDelete>(method, self.agents_delete(p))
            }
            "agents.recordTurn" => {
                let p: AgentsRecordTurnParams =
                    parse_params::<rpc_method::AgentsRecordTurn>(method, params)?;
                reply::<rpc_method::AgentsRecordTurn>(method, self.agents_record_turn(p))
            }
            "settings.get" => reply::<rpc_method::SettingsGet>(method, self.settings.clone()),
            "settings.set" => {
                let p: SettingsSetParams = parse_params::<rpc_method::SettingsSet>(method, params)?;
                reply::<rpc_method::SettingsSet>(method, self.settings_set(p))
            }
            "extensions.list" => {
                let res = self.extensions_list_result();
                reply::<rpc_method::ExtensionsList>(method, res)
            }
            "extensions.toggle" => {
                let p: ExtensionsToggleParams =
                    parse_params::<rpc_method::ExtensionsToggle>(method, params)?;
                reply::<rpc_method::ExtensionsToggle>(method, self.extensions_toggle(&p)?)
            }
            "extensions.runCommand" => {
                let p: ExtensionsRunCommandParams =
                    parse_params::<rpc_method::ExtensionsRunCommand>(method, params)?;
                reply::<rpc_method::ExtensionsRunCommand>(method, self.extensions_run_command(&p)?)
            }
            "extensions.getSource" => {
                let p: ExtensionIdParams =
                    parse_params::<rpc_method::ExtensionsGetSource>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let lang = self.settings.language;
                let vault = self.open.as_mut().map(|o| &mut o.vault);
                reply::<rpc_method::ExtensionsGetSource>(
                    method,
                    get_extension_source(fs.as_ref(), vault, &p.id, lang)?,
                )
            }
            "extensions.saveSource" => {
                let p: ExtensionSaveSourceParams =
                    parse_params::<rpc_method::ExtensionsSaveSource>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let lang = self.settings.language;
                // Saved here is approved here: not saved when that cannot be written down.
                if let Some(open) = &self.open
                    && builtin_override_rel_path(p.id.trim()).is_some()
                {
                    approvals_can_be_written(fs.as_ref(), open.vault.root_path(), lang)?;
                }
                let res = {
                    let vault = self.open.as_mut().map(|o| &mut o.vault);
                    save_extension_source(fs.as_ref(), vault, &p, lang)?
                };
                if res.built_in
                    && let Some(rel) = res.file_path.as_deref()
                    && let Some(root) = self.open.as_ref().map(|o| o.vault.root_path().to_owned())
                {
                    let now_ms = self.clock.now_utc_ms();
                    let index = self.open.as_ref().map(|o| &o.index);
                    with_newest(|| {
                        record_device_approval(
                            fs.as_ref(),
                            &root,
                            SavedSource {
                                rel_path: rel,
                                id: &res.id,
                                source: &res.source,
                            },
                            index,
                            now_ms,
                            lang,
                        )
                    })?;
                }
                if let Some(open) = self.open.as_mut() {
                    open.sync_events();
                }
                let rev = self.ext_runtime.bump_revision();
                self.emit(ShellEvent::ExtensionsChanged { revision: rev });
                self.emit_theme_changed();
                reply::<rpc_method::ExtensionsSaveSource>(method, res)
            }
            "extensions.restoreBuiltIn" => {
                let p: ExtensionIdParams =
                    parse_params::<rpc_method::ExtensionsRestoreBuiltIn>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let lang = self.settings.language;
                let res = {
                    let vault = self.open.as_ref().map(|o| &o.vault);
                    restore_builtin_extension(fs.as_ref(), vault, &p.id, lang)?
                };
                let rev = self.ext_runtime.bump_revision();
                self.emit(ShellEvent::ExtensionsChanged { revision: rev });
                self.emit_theme_changed();
                reply::<rpc_method::ExtensionsRestoreBuiltIn>(method, res)
            }
            "macros.list" => {
                let root = self.open.as_ref().map(|o| o.vault.root_path().to_owned());
                reply::<rpc_method::MacrosList>(
                    method,
                    crate::extensions_m9b::macros_list(
                        self.fs.as_ref(),
                        root.as_deref(),
                        self.settings.language,
                    ),
                )
            }
            "macros.save" => {
                let p: crate::protocol::MacrosSaveParams =
                    parse_params::<rpc_method::MacrosSave>(method, params)?;
                let root = self
                    .open
                    .as_ref()
                    .map(|o| o.vault.root_path().to_owned())
                    .ok_or_else(RpcError::vault_not_open)?;
                let now_ms = self.clock.now_utc_ms();
                reply::<rpc_method::MacrosSave>(
                    method,
                    with_newest(|| {
                        crate::extensions_m9b::macros_save(
                            self.fs.as_ref(),
                            &root,
                            &p,
                            self.settings.language,
                            now_ms,
                        )
                    })?,
                )
            }
            "macros.delete" => {
                let p: crate::protocol::MacrosDeleteParams =
                    parse_params::<rpc_method::MacrosDelete>(method, params)?;
                let root = self
                    .open
                    .as_ref()
                    .map(|o| o.vault.root_path().to_owned())
                    .ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::MacrosDelete>(
                    method,
                    with_newest(|| {
                        crate::extensions_m9b::macros_delete(
                            self.fs.as_ref(),
                            &root,
                            &p,
                            self.settings.language,
                        )
                    })?,
                )
            }
            "macros.expand" => {
                let p: crate::protocol::MacrosExpandParams =
                    parse_params::<rpc_method::MacrosExpand>(method, params)?;
                reply::<rpc_method::MacrosExpand>(method, self.macros_expand_with_runtime(&p))
            }
            "extensions.approvalReview" => {
                let p: crate::protocol::ExtensionApprovalReviewParams =
                    parse_params::<rpc_method::ExtensionsApprovalReview>(method, params)?;
                let root = self.open.as_ref().map(|o| o.vault.root_path().to_owned());
                let index = self.open.as_ref().map(|o| &o.index);
                reply::<rpc_method::ExtensionsApprovalReview>(
                    method,
                    crate::extensions_m9b::extensions_approval_review(
                        self.fs.as_ref(),
                        root.as_deref(),
                        index,
                        &p,
                        self.settings.language,
                    )?,
                )
            }
            "extensions.approveVersion" => {
                let p: crate::protocol::ExtensionApproveVersionParams =
                    parse_params::<rpc_method::ExtensionsApproveVersion>(method, params)?;
                let res = self.extensions_approve_version_impl(&p)?;
                reply::<rpc_method::ExtensionsApproveVersion>(method, res)
            }
            "extensions.getSettings" => {
                let p: crate::protocol::ExtensionSettingsParams =
                    parse_params::<rpc_method::ExtensionsGetSettings>(method, params)?;
                let vault = self.open.as_mut().map(|o| &mut o.vault);
                let res = crate::extensions_m9b::extensions_get_settings(
                    &mut self.ext_runtime,
                    vault,
                    &p,
                    self.settings.language,
                )?;
                reply::<rpc_method::ExtensionsGetSettings>(method, res)
            }
            "extensions.setSetting" => {
                let p: crate::protocol::ExtensionSetSettingParams =
                    parse_params::<rpc_method::ExtensionsSetSetting>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let before = open
                    .vault
                    .store_ref()
                    .key_snapshot(&crate::extensions_m9b::settings_key_of(&p.extension_id));
                let res = crate::extensions_m9b::extensions_set_setting(
                    &mut self.ext_runtime,
                    &mut open.vault,
                    &p,
                    self.settings.language,
                )?;
                // Saved now, so a plugin host opened next (a command, a view) reads them; a
                // failure is this request's answer, and the setting it refused is not saved later.
                if let Err(error) = self.persist_device_store(SaveTrigger::Answer) {
                    if let Some(open) = self.open.as_mut() {
                        open.vault.store().restore_key(before);
                    }
                    return Err(crate::extensions_m9b::settings_save_error(
                        &res.title,
                        &error,
                        self.settings.language,
                    ));
                }
                // Views and commands read the setting anew (`brulion.setting`).
                let rev = self.ext_runtime.bump_revision();
                self.emit(ShellEvent::ExtensionsChanged { revision: rev });
                reply::<rpc_method::ExtensionsSetSetting>(method, res)
            }
            "extensions.resetSettings" => {
                let p: crate::protocol::ExtensionSettingsParams =
                    parse_params::<rpc_method::ExtensionsResetSettings>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let before = open
                    .vault
                    .store_ref()
                    .key_snapshot(&crate::extensions_m9b::settings_key_of(&p.extension_id));
                let res = crate::extensions_m9b::extensions_reset_settings(
                    &mut self.ext_runtime,
                    &mut open.vault,
                    &p,
                    self.settings.language,
                )?;
                // Saved now, so a plugin host opened next (a command, a view) reads them; a
                // failure is this request's answer, and the setting it refused is not saved later.
                if let Err(error) = self.persist_device_store(SaveTrigger::Answer) {
                    if let Some(open) = self.open.as_mut() {
                        open.vault.store().restore_key(before);
                    }
                    return Err(crate::extensions_m9b::settings_save_error(
                        &res.title,
                        &error,
                        self.settings.language,
                    ));
                }
                let rev = self.ext_runtime.bump_revision();
                self.emit(ShellEvent::ExtensionsChanged { revision: rev });
                reply::<rpc_method::ExtensionsResetSettings>(method, res)
            }
            "extensions.contributions" => {
                let p: crate::protocol::ExtensionContributionsParams =
                    parse_params::<rpc_method::ExtensionsContributions>(method, params)?;
                let res = self.extension_contributions(&p);
                reply::<rpc_method::ExtensionsContributions>(method, res)
            }
            "extensions.activateContribution" => {
                let p: crate::protocol::ExtensionActivateContributionParams =
                    parse_params::<rpc_method::ExtensionsActivateContribution>(method, params)?;
                let res = self.extensions_activate_contribution_impl(&p)?;
                reply::<rpc_method::ExtensionsActivateContribution>(method, res)
            }
            "extensions.answerQuestion" => {
                let p: crate::protocol::ExtensionAnswerQuestionParams =
                    parse_params::<rpc_method::ExtensionsAnswerQuestion>(method, params)?;
                let res = self.answer_waiting_command(&p)?;
                reply::<rpc_method::ExtensionsAnswerQuestion>(method, res)
            }
            "extensions.sandboxRenderView" => {
                let p: crate::protocol::ExtensionSandboxRenderViewParams =
                    parse_params::<rpc_method::ExtensionsSandboxRenderView>(method, params)?;
                let res = self.extensions_render_view_impl(&p);
                reply::<rpc_method::ExtensionsSandboxRenderView>(method, res)
            }
            "extensions.sandboxEvalConsole" => {
                let p: crate::protocol::ExtensionSandboxEvalConsoleParams =
                    parse_params::<rpc_method::ExtensionsSandboxEvalConsole>(method, params)?;
                let vault = self.open.as_ref().map(|o| &o.vault);
                let index = self.open.as_ref().map(|o| &o.index);
                let date = self.clock.now_local().date();
                reply::<rpc_method::ExtensionsSandboxEvalConsole>(
                    method,
                    crate::extensions_m9b::extensions_sandbox_eval_console(
                        self.fs.as_ref(),
                        vault,
                        index,
                        &self.extension_enabled,
                        &p,
                        self.settings.language,
                        date,
                    ),
                )
            }
            "backups.list" => reply::<rpc_method::BackupsList>(method, self.backups_list()),
            "backups.create" => reply::<rpc_method::BackupsCreate>(method, self.backups_create()?),
            "io.formats" => {
                reply::<rpc_method::IoFormats>(method, build_io_formats(self.settings.language))
            }
            "io.exportPlan" => {
                let p: IoExportPlanParams =
                    parse_params::<rpc_method::IoExportPlan>(method, params)?;
                let today = self.clock.now_local().date();
                let language = self.settings.language;
                let open = self.require_vault()?;
                reply::<rpc_method::IoExportPlan>(
                    method,
                    build_io_export_plan(
                        &open.vault,
                        &open.index,
                        &open.name,
                        &p,
                        today,
                        language,
                    )?,
                )
            }
            "projects.list" => reply::<rpc_method::ProjectsList>(
                method,
                ProjectsListResult {
                    projects: self.projects.clone(),
                },
            ),
            "flashcards.due" => {
                let now_local = self.clock.now_local();
                let offset = utc_offset_ms(now_local, self.clock.now_utc_ms());
                let language = self.settings.language;
                let overlays = self.unlocked_flashcard_overlays()?;
                let overlay_refs: Vec<(&str, &str)> = overlays
                    .iter()
                    .map(|(p, t)| (p.as_str(), t.as_str()))
                    .collect();
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::FlashcardsDue>(
                    method,
                    build_flashcards_due_at(
                        &mut open.vault,
                        &open.index,
                        now_local,
                        offset,
                        language,
                        &overlay_refs,
                    ),
                )
            }
            "flashcards.review" => {
                let p: FlashcardReviewParams =
                    parse_params::<rpc_method::FlashcardsReview>(method, params)?;
                let now_local = self.clock.now_local();
                let now_utc_ms = self.clock.now_utc_ms();
                let language = self.settings.language;
                let overlays = self.unlocked_flashcard_overlays()?;
                let overlay_refs: Vec<(&str, &str)> = overlays
                    .iter()
                    .map(|(p, t)| (p.as_str(), t.as_str()))
                    .collect();
                let outcome = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let outcome = review_flashcard_with_undo(
                        &mut open.vault,
                        &open.index,
                        &p,
                        now_local,
                        now_utc_ms,
                        language,
                        &overlay_refs,
                    )?;
                    open.sync_events();
                    outcome
                };
                for (enc_path, plaintext) in outcome.unlocked_updates {
                    let _ = self.encrypt_and_write_unlocked_note(&enc_path, &plaintext)?;
                }
                reply::<rpc_method::FlashcardsReview>(method, outcome.result)
            }
            "flashcards.undo" => {
                let p: FlashcardsUndoParams =
                    parse_params::<rpc_method::FlashcardsUndo>(method, params)?;
                let now_local = self.clock.now_local();
                let now_utc_ms = self.clock.now_utc_ms();
                let language = self.settings.language;
                let overlays = self.unlocked_flashcard_overlays()?;
                let overlay_refs: Vec<(&str, &str)> = overlays
                    .iter()
                    .map(|(p, t)| (p.as_str(), t.as_str()))
                    .collect();
                let (outcome, unlocked_updates) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let res = undo_flashcard_review_with_overlay(
                        &mut open.vault,
                        &open.index,
                        &p.steps,
                        now_local,
                        now_utc_ms,
                        language,
                        &overlay_refs,
                    )?;
                    open.sync_events();
                    res
                };
                for (enc_path, plaintext) in unlocked_updates {
                    let _ = self.encrypt_and_write_unlocked_note(&enc_path, &plaintext)?;
                }
                reply::<rpc_method::FlashcardsUndo>(
                    method,
                    FlashcardsUndoResult {
                        undone: outcome.undone,
                        steps_undone: outcome.steps_undone,
                    },
                )
            }
            "flashcards.stats" => {
                let now_local = self.clock.now_local();
                let offset = utc_offset_ms(now_local, self.clock.now_utc_ms());
                let language = self.settings.language;
                let overlays = self.unlocked_flashcard_overlays()?;
                let overlay_refs: Vec<(&str, &str)> = overlays
                    .iter()
                    .map(|(p, t)| (p.as_str(), t.as_str()))
                    .collect();
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::FlashcardsStats>(
                    method,
                    build_flashcards_stats_at(
                        &mut open.vault,
                        &open.index,
                        now_local,
                        offset,
                        language,
                        &overlay_refs,
                    ),
                )
            }
            "flashcards.getSettings" => {
                let open = self.require_vault()?;
                reply::<rpc_method::FlashcardsGetSettings>(
                    method,
                    get_flashcards_settings(&open.vault),
                )
            }
            "flashcards.saveSettings" => {
                let p: FlashcardsSaveSettingsParams =
                    parse_params::<rpc_method::FlashcardsSaveSettings>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::FlashcardsSaveSettings>(
                    method,
                    save_flashcards_settings(&mut open.vault, &p)?,
                )
            }
            "flashcards.fitFsrs" => {
                let p: FlashcardsFitParams =
                    parse_optional_params::<rpc_method::FlashcardsFitFsrs>(method, params)?;
                let language = self.settings.language;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::FlashcardsFitFsrs>(
                    method,
                    fit_flashcards_fsrs(&mut open.vault, &p, language)?,
                )
            }
            "flashcards.saveOcclusion" => {
                let p: FlashcardsSaveOcclusionParams =
                    parse_params::<rpc_method::FlashcardsSaveOcclusion>(method, params)?;
                let norm = normalize_page_id(&p.page_id)?;
                let (current, _) = self.page_text_for_write(&norm)?;
                let next = note_with_occlusion_masks(&current, &p)?;
                let changed = next != current;
                if changed {
                    self.page_write(&PageWriteParams {
                        page_id: norm.clone(),
                        content: next,
                        title: None,
                        base_content: Some(current),
                        vault_path: None,
                    })?;
                }
                reply::<rpc_method::FlashcardsSaveOcclusion>(
                    method,
                    FlashcardsSaveOcclusionResult {
                        page_id: norm,
                        image_line: p.image_line,
                        masks: p.masks.len(),
                        changed,
                    },
                )
            }
            "habits.summary" => {
                let today = self.clock.now_local().date();
                let language = self.settings.language;
                let fs = Arc::clone(&self.fs);
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::HabitsSummary>(
                    method,
                    build_habits_summary(
                        fs.as_ref(),
                        &mut open.vault,
                        &open.index,
                        today,
                        language,
                    ),
                )
            }
            "habits.toggle" => {
                let p: HabitsToggleParams =
                    parse_params::<rpc_method::HabitsToggle>(method, params)?;
                let ctx = self.planning_context();
                let fs = Arc::clone(&self.fs);
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let (result, modified) = with_newest(|| {
                    toggle_habit(
                        fs.as_ref(),
                        &mut open.vault,
                        &mut open.index,
                        &p,
                        ctx.now_local,
                        &ctx.tz,
                        ctx.language,
                    )
                })?;
                self.follow_habit_check(&modified);
                reply::<rpc_method::HabitsToggle>(method, result)
            }
            "habits.create" => {
                let p: HabitsCreateParams =
                    parse_params::<rpc_method::HabitsCreate>(method, params)?;
                let today = self.clock.now_local().date();
                let language = self.settings.language;
                let fs = Arc::clone(&self.fs);
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let result = with_newest(|| {
                    create_habit(
                        fs.as_ref(),
                        &mut open.vault,
                        &open.index,
                        &p,
                        today,
                        language,
                    )
                })?;
                if p.write_to_markdown {
                    open.sync_events();
                }
                reply::<rpc_method::HabitsCreate>(method, result)
            }
            "habits.update" => {
                let p: HabitsUpdateParams =
                    parse_params::<rpc_method::HabitsUpdate>(method, params)?;
                let today = self.clock.now_local().date();
                let language = self.settings.language;
                let fs = Arc::clone(&self.fs);
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::HabitsUpdate>(
                    method,
                    with_newest(|| {
                        update_habit(
                            fs.as_ref(),
                            &mut open.vault,
                            &open.index,
                            &p,
                            today,
                            language,
                        )
                    })?,
                )
            }
            "habits.delete" => {
                let p: HabitsDeleteParams =
                    parse_params::<rpc_method::HabitsDelete>(method, params)?;
                let language = self.settings.language;
                let fs = Arc::clone(&self.fs);
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::HabitsDelete>(
                    method,
                    with_newest(|| {
                        delete_habit(fs.as_ref(), &mut open.vault, &open.index, &p, language)
                    })?,
                )
            }
            "habits.log" => {
                let p: HabitsLogParams = parse_params::<rpc_method::HabitsLog>(method, params)?;
                let ctx = self.planning_context();
                let fs = Arc::clone(&self.fs);
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let (result, modified) = with_newest(|| {
                    log_habit(
                        fs.as_ref(),
                        &mut open.vault,
                        &mut open.index,
                        &p,
                        ctx.now_local,
                        &ctx.tz,
                        ctx.language,
                    )
                })?;
                self.follow_habit_check(&modified);
                reply::<rpc_method::HabitsLog>(method, result)
            }
            "gym.summary" => {
                let p: GymSummaryParams =
                    parse_optional_params::<rpc_method::GymSummary>(method, params)?;
                let today = self.clock.now_local().date();
                let language = self.settings.language;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::GymSummary>(
                    method,
                    build_gym_summary(&mut open.vault, &open.index, &p, today, language),
                )
            }
            "gym.logSet" => {
                let p: GymLogSetParams = parse_params::<rpc_method::GymLogSet>(method, params)?;
                let ctx = self.planning_context();
                let mut notes = self.open_notes()?;
                let vault_path = notes.vault.root_path().to_string();
                let result = log_gym_set(&mut notes, &p, &ctx)?;
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Journal,
                });
                reply::<rpc_method::GymLogSet>(method, result)
            }
            "gym.startPlan" => {
                let p: GymStartPlanParams =
                    parse_params::<rpc_method::GymStartPlan>(method, params)?;
                let ctx = self.planning_context();
                let mut notes = self.open_notes()?;
                let vault_path = notes.vault.root_path().to_string();
                let result = start_gym_plan(&mut notes, &p, &ctx)?;
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Journal,
                });
                reply::<rpc_method::GymStartPlan>(method, result)
            }
            "gym.toggleExercise" => {
                let p: GymToggleExerciseParams =
                    parse_params::<rpc_method::GymToggleExercise>(method, params)?;
                let ctx = self.planning_context();
                let mut notes = self.open_notes()?;
                let vault_path = notes.vault.root_path().to_string();
                let result = toggle_gym_exercise(&mut notes, &p, &ctx)?;
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Journal,
                });
                reply::<rpc_method::GymToggleExercise>(method, result)
            }
            "gym.logWeight" => {
                let p: GymLogWeightParams =
                    parse_params::<rpc_method::GymLogWeight>(method, params)?;
                let ctx = self.planning_context();
                let mut notes = self.open_notes()?;
                let vault_path = notes.vault.root_path().to_string();
                let result = log_gym_weight(&mut notes, &p, &ctx)?;
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Journal,
                });
                reply::<rpc_method::GymLogWeight>(method, result)
            }
            "gym.exercises" => {
                let p: GymExercisesParams =
                    parse_optional_params::<rpc_method::GymExercises>(method, params)?;
                reply::<rpc_method::GymExercises>(
                    method,
                    search_gym_exercises(&p, self.settings.language),
                )
            }
            "canvas.read" => {
                let p: CanvasReadParams = parse_params::<rpc_method::CanvasRead>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::CanvasRead>(
                    method,
                    read_canvas_document(&mut open.vault, &p.canvas_id)?,
                )
            }
            "canvas.save" => {
                let p: CanvasSaveParams = parse_params::<rpc_method::CanvasSave>(method, params)?;
                self.require_notebook(p.vault_path.as_deref())?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let saved = save_canvas_document(&mut open.vault, &mut open.index, &p)?;
                let vault_path = open.vault.root_path().to_string();
                if saved.change != CanvasFileChange::None {
                    self.emit(ShellEvent::VaultChanged {
                        vault_path,
                        reason: if p.from_view && saved.change == CanvasFileChange::Changed {
                            VaultChangeReason::Canvas
                        } else {
                            VaultChangeReason::Pages
                        },
                    });
                }
                reply::<rpc_method::CanvasSave>(method, saved)
            }
            "conflicts.list" => {
                let ctx = self.view_context();
                let now_ms = self.clock.now_utc_ms();
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let result = list_conflicts(&mut open.vault, &ctx, now_ms);
                open.sync_events();
                reply::<rpc_method::ConflictsList>(method, result)
            }
            "conflicts.resolve" => {
                let p: ConflictsResolveParams =
                    parse_params::<rpc_method::ConflictsResolve>(method, params)?;
                reply::<rpc_method::ConflictsResolve>(method, self.conflicts_resolve(&p)?)
            }
            "replace.preview" => {
                let p: ReplacePreviewParams =
                    parse_params::<rpc_method::ReplacePreview>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::ReplacePreview>(
                    method,
                    preview_replace(&mut open.vault, &open.index, &p)?,
                )
            }
            "replace.apply" => {
                let p: ReplaceApplyParams =
                    parse_params::<rpc_method::ReplaceApply>(method, params)?;
                let (mut result, written, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let (res, written) = apply_replace(
                        &mut open.vault,
                        &mut open.index,
                        &mut self.sessions,
                        &p,
                        self.replace_undo_limit,
                    )?;
                    if res.modified_pages > 0 {
                        open.stats_cache.mark_reconcile();
                    }
                    (res, written, open.vault.root_path().to_string())
                };
                if result.modified_pages > 0 {
                    // Only the last replace is undone; without `written` it was too large.
                    self.replace_undo = None;
                    if !written.is_empty() {
                        let token = self.next_unique_id("replace");
                        result.undo_token = Some(token.clone());
                        self.replace_undo = Some(ReplaceUndo::new(token, written));
                    }
                    self.emit(ShellEvent::VaultChanged {
                        vault_path,
                        reason: VaultChangeReason::Pages,
                    });
                }
                reply::<rpc_method::ReplaceApply>(method, result)
            }
            "replace.undo" => {
                let p: ReplaceUndoParams = parse_params::<rpc_method::ReplaceUndo>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let undo = self
                    .replace_undo
                    .as_mut()
                    .filter(|undo| undo.token() == p.token)
                    .ok_or_else(|| RpcError::not_found("This replace can no longer be undone"))?;
                let result =
                    undo_replace(&mut open.vault, &mut open.index, &mut self.sessions, undo);
                let vault_path = open.vault.root_path().to_string();
                if undo.is_empty() {
                    self.replace_undo = None;
                }
                if result.restored_pages > 0 {
                    open.stats_cache.mark_reconcile();
                    self.emit(ShellEvent::VaultChanged {
                        vault_path,
                        reason: VaultChangeReason::Pages,
                    });
                }
                reply::<rpc_method::ReplaceUndo>(method, result)
            }
            "attachments.list" => {
                let p: AttachmentsListParams =
                    parse_optional_params::<rpc_method::AttachmentsList>(method, params)?;
                let ctx = self.view_context();
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::AttachmentsList>(
                    method,
                    list_attachments(&mut open.vault, &open.index, &p, &ctx),
                )
            }
            "lock.status" => reply::<rpc_method::LockStatus>(method, self.lock_status()),
            "lock.unlock" => {
                let p: LockUnlockParams = parse_params::<rpc_method::LockUnlock>(method, params)?;
                reply::<rpc_method::LockUnlock>(method, self.lock_unlock(&p))
            }
            "lock.lock" => reply::<rpc_method::LockLock>(method, self.lock_now()),
            "lock.configure" => {
                let p: LockConfigureParams =
                    parse_optional_params::<rpc_method::LockConfigure>(method, params)?;
                reply::<rpc_method::LockConfigure>(method, self.lock_configure(&p)?)
            }
            "lock.activity" => {
                let p: LockActivityParams =
                    parse_params::<rpc_method::LockActivity>(method, params)?;
                reply::<rpc_method::LockActivity>(method, self.lock_activity(&p))
            }
            "encryption.status" => {
                let p: PageIdParams = parse_params::<rpc_method::EncryptionStatus>(method, params)?;
                reply::<rpc_method::EncryptionStatus>(method, self.encryption_status(&p.page_id)?)
            }
            "encryption.unlockNote" => {
                let p: EncryptionUnlockNoteParams =
                    parse_params::<rpc_method::EncryptionUnlockNote>(method, params)?;
                reply::<rpc_method::EncryptionUnlockNote>(method, self.encryption_unlock_note(&p)?)
            }
            "encryption.lockNote" => {
                let p: EncryptionLockNoteParams =
                    parse_optional_params::<rpc_method::EncryptionLockNote>(method, params)?;
                reply::<rpc_method::EncryptionLockNote>(method, self.encryption_lock_note(&p)?)
            }
            "encryption.encryptNote" => {
                let p: EncryptionEncryptNoteParams =
                    parse_params::<rpc_method::EncryptionEncryptNote>(method, params)?;
                let result = self.encryption_encrypt_note(&p)?;
                self.forget_replaced_text(&p.page_id);
                reply::<rpc_method::EncryptionEncryptNote>(method, result)
            }
            "encryption.decryptNotePermanently" => {
                let p: EncryptionDecryptNoteParams =
                    parse_params::<rpc_method::EncryptionDecryptNotePermanently>(method, params)?;
                reply::<rpc_method::EncryptionDecryptNotePermanently>(
                    method,
                    self.encryption_decrypt_note_permanently(&p)?,
                )
            }
            "encryption.encryptInline" => {
                let p: EncryptionEncryptInlineParams =
                    parse_params::<rpc_method::EncryptionEncryptInline>(method, params)?;
                let result = self.encryption_encrypt_inline(&p)?;
                self.forget_replaced_text(&p.page_id);
                reply::<rpc_method::EncryptionEncryptInline>(method, result)
            }
            "encryption.decryptInline" => {
                let p: EncryptionDecryptInlineParams =
                    parse_params::<rpc_method::EncryptionDecryptInline>(method, params)?;
                reply::<rpc_method::EncryptionDecryptInline>(
                    method,
                    self.encryption_decrypt_inline(&p)?,
                )
            }
            "notifications.list" => {
                reply::<rpc_method::NotificationsList>(method, self.notifications_list())
            }
            "notifications.markAllRead" => reply::<rpc_method::NotificationsMarkAllRead>(
                method,
                self.notifications_mark_all_read(),
            ),
            "trash.list" => {
                let tz = self.time_zone.clone();
                let open = self.require_vault()?;
                reply::<rpc_method::TrashList>(method, build_trash_list(&open.vault, &tz))
            }
            "trash.restore" => {
                let p: TrashPathParams = parse_params::<rpc_method::TrashRestore>(method, params)?;
                reply::<rpc_method::TrashRestore>(method, self.trash_restore(&p.trash_path)?)
            }
            "trash.deletePermanent" => {
                let p: TrashPathParams =
                    parse_params::<rpc_method::TrashDeletePermanent>(method, params)?;
                reply::<rpc_method::TrashDeletePermanent>(
                    method,
                    self.trash_delete_permanent(&p.trash_path)?,
                )
            }
            "trash.empty" => reply::<rpc_method::TrashEmpty>(method, self.trash_empty()?),
            "history.list" => {
                let p: PageIdParams = parse_params::<rpc_method::HistoryList>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::HistoryList>(
                    method,
                    build_history_list(&mut open.vault, &p.page_id)?,
                )
            }
            "history.read" => {
                let p: HistorySnapshotParams =
                    parse_params::<rpc_method::HistoryRead>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::HistoryRead>(
                    method,
                    read_history_snapshot(&mut open.vault, &p)?,
                )
            }
            "history.restore" => {
                let p: HistorySnapshotParams =
                    parse_params::<rpc_method::HistoryRestore>(method, params)?;
                reply::<rpc_method::HistoryRestore>(method, self.history_restore(&p)?)
            }
            "cleanup.scan" => {
                reply::<rpc_method::CleanupScan>(method, cleanup_scan_result(self.cleanup_scan()?))
            }
            "cleanup.trash" => {
                let p: CleanupTrashParams =
                    parse_params::<rpc_method::CleanupTrash>(method, params)?;
                reply::<rpc_method::CleanupTrash>(method, self.cleanup_trash(&p)?)
            }
            "periodic.list" => {
                let p: PeriodicListParams =
                    parse_optional_params::<rpc_method::PeriodicList>(method, params)?;
                let ctx = self.lifecycle_context();
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::PeriodicList>(
                    method,
                    build_periodic_list(&mut open.vault, &p, &ctx),
                )
            }
            "periodic.open" => {
                let p: PeriodicOpenParams =
                    parse_params::<rpc_method::PeriodicOpen>(method, params)?;
                reply::<rpc_method::PeriodicOpen>(method, self.periodic_open(&p)?)
            }
            "templates.list" => {
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::TemplatesList>(method, build_templates_list(&mut open.vault))
            }
            "templates.createPage" => {
                let p: TemplateCreatePageParams =
                    parse_params::<rpc_method::TemplatesCreatePage>(method, params)?;
                reply::<rpc_method::TemplatesCreatePage>(method, self.templates_create_page(&p)?)
            }
            "templates.saveFromPage" => {
                let p: TemplateSaveFromPageParams =
                    parse_params::<rpc_method::TemplatesSaveFromPage>(method, params)?;
                reply::<rpc_method::TemplatesSaveFromPage>(
                    method,
                    self.templates_save_from_page(&p)?,
                )
            }
            "stats.summary" => {
                let p: StatsSummaryParams =
                    parse_optional_params::<rpc_method::StatsSummary>(method, params)?;
                reply::<rpc_method::StatsSummary>(method, self.stats_summary(&p)?)
            }
            "page.qr" => {
                let p: PageQrParams = parse_params::<rpc_method::PageQr>(method, params)?;
                reply::<rpc_method::PageQr>(method, self.page_qr(&p)?)
            }
            "dates.parse" => {
                let p: DatesParseParams = parse_params::<rpc_method::DatesParse>(method, params)?;
                reply::<rpc_method::DatesParse>(
                    method,
                    parse_date_phrase(
                        &p,
                        self.clock.now_local(),
                        &self.time_zone,
                        self.settings.language,
                    ),
                )
            }
            "vim.feed" => {
                let p: VimFeedParams = parse_params::<rpc_method::VimFeed>(method, params)?;
                let answer = self.vim_session.feed(&p);
                self.vim_holds_encrypted_text |=
                    p.page_id.as_deref().is_none_or(is_encrypted_note_path);
                self.vim_command_line_active = !answer.command_buffer.is_empty()
                    && answer.status_text == answer.command_buffer;
                if self.is_key_of_locked_note(&p, notes_just_locked) {
                    self.forget_vim_text();
                    if !answer.command_buffer.is_empty() && answer.mode == "normal" {
                        self.vim_session.reset(&VimResetParams { mode: None });
                        self.vim_command_line_active = false;
                    }
                }
                reply::<rpc_method::VimFeed>(method, answer)
            }
            "vim.reset" => {
                let p: VimResetParams =
                    parse_optional_params::<rpc_method::VimReset>(method, params)?;
                self.vim_command_line_active = false;
                reply::<rpc_method::VimReset>(method, self.vim_session.reset(&p))
            }
            "comments.list" => {
                let p: PageIdParams = parse_params::<rpc_method::CommentsList>(method, params)?;
                let tz = self.time_zone.clone();
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::CommentsList>(
                    method,
                    list_page_comments(&mut open.vault, &p.page_id, &tz)?,
                )
            }
            "comments.add" => {
                let p: CommentsAddParams = parse_params::<rpc_method::CommentsAdd>(method, params)?;
                let now_local = self.clock.now_local();
                let tz = self.time_zone.clone();
                let (result, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let res =
                        add_page_comment(&mut open.vault, &mut open.index, &p, now_local, &tz)?;
                    (res, open.vault.root_path().to_string())
                };
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
                reply::<rpc_method::CommentsAdd>(method, result)
            }
            "comments.resolve" => {
                let p: CommentsResolveParams =
                    parse_params::<rpc_method::CommentsResolve>(method, params)?;
                let tz = self.time_zone.clone();
                let (result, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let res = resolve_page_comment(&mut open.vault, &mut open.index, &p, &tz)?;
                    (res, open.vault.root_path().to_string())
                };
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
                reply::<rpc_method::CommentsResolve>(method, result)
            }
            "comments.delete" => {
                let p: CommentsDeleteParams =
                    parse_params::<rpc_method::CommentsDelete>(method, params)?;
                let tz = self.time_zone.clone();
                let (result, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let res = delete_page_comment(&mut open.vault, &mut open.index, &p, &tz)?;
                    (res, open.vault.root_path().to_string())
                };
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
                reply::<rpc_method::CommentsDelete>(method, result)
            }
            "themes.list" => {
                let dark = self.settings.dark;
                let tz = self.time_zone.clone();
                let active_path = self.active_theme_path.clone();
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::ThemesList>(
                    method,
                    list_theme_pages(
                        &mut open.vault,
                        &open.index,
                        active_path.as_deref(),
                        dark,
                        &tz,
                    ),
                )
            }
            "themes.apply" => {
                let p: ThemesApplyParams =
                    parse_optional_params::<rpc_method::ThemesApply>(method, params)?;
                reply::<rpc_method::ThemesApply>(method, self.themes_apply(&p)?)
            }
            "drawing.list" => {
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::DrawingList>(method, list_drawings(&mut open.vault))
            }
            "drawing.read" => {
                let p: DrawingReadParams = parse_params::<rpc_method::DrawingRead>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let bases = &mut self.drawing_bases;
                let scene = read_drawing_scene(&mut open.vault, &open.index, bases, &p)?;
                reply::<rpc_method::DrawingRead>(method, scene)
            }
            "drawing.save" => {
                let p: DrawingSaveParams = parse_params::<rpc_method::DrawingSave>(method, params)?;
                self.require_notebook(p.vault_path.as_deref())?;
                let now_ms = self.clock.now_utc_ms();
                let (result, inserted_page, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let (res, inserted) = save_drawing_scene(
                        &mut open.vault,
                        &mut open.index,
                        &mut self.drawing_bases,
                        &p,
                        now_ms,
                    )?;
                    (res, inserted, open.vault.root_path().to_string())
                };
                if let Some(page_id) = inserted_page
                    && let Some(open) = self.open.as_mut()
                    && let Some(updated_text) = open.vault.read_text(&page_id)
                    && let Some(session) = self.sessions.get_mut(&page_id)
                {
                    session.sync_from_source(&updated_text);
                }
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
                reply::<rpc_method::DrawingSave>(method, result)
            }
            "drawing.importExcalidraw" => {
                let p: DrawingImportExcalidrawParams =
                    parse_params::<rpc_method::DrawingImportExcalidraw>(method, params)?;
                let now_ms = self.clock.now_utc_ms();
                let (result, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let res =
                        import_excalidraw_drawing(&mut open.vault, &mut open.index, &p, now_ms)?;
                    (res, open.vault.root_path().to_string())
                };
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
                reply::<rpc_method::DrawingImportExcalidraw>(method, result)
            }
            "canvas.list" => {
                let ctx = self.view_context();
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::CanvasList>(
                    method,
                    list_canvas_documents(&mut open.vault, &ctx),
                )
            }
            "bases.list" => {
                let ctx = self.view_context();
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::BasesList>(method, list_bases(&mut open.vault, &ctx))
            }
            "bases.evaluate" => {
                let p: BasesEvaluateParams =
                    parse_optional_params::<rpc_method::BasesEvaluate>(method, params)?;
                let now = self.clock.now_local();
                let tz = self.time_zone.clone();
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::BasesEvaluate>(
                    method,
                    evaluate_base_request(&mut open.vault, &open.index, &p, now, tz)?,
                )
            }
            "bases.save" => {
                let p: BasesSaveParams = parse_params::<rpc_method::BasesSave>(method, params)?;
                let today = self.clock.now_local().date();
                let (result, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let res = save_base_or_row_edit(&mut open.vault, &mut open.index, &p, today)?;
                    (res, open.vault.root_path().to_string())
                };
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
                reply::<rpc_method::BasesSave>(method, result)
            }
            "bases.saveCells" => {
                let p: BasesSaveCellsParams =
                    parse_params::<rpc_method::BasesSaveCells>(method, params)?;
                let today = self.clock.now_local().date();
                let (result, written_pages, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let (res, written) = save_base_cells(&mut open.vault, &p, today);
                    if !written.is_empty() {
                        open.sync_events();
                    }
                    (res, written, open.vault.root_path().to_string())
                };
                for (norm_path, content) in written_pages {
                    if let Some(session) = self.sessions.get_mut(&norm_path) {
                        session.sync_from_source(&content);
                    }
                }
                if result.modified_pages > 0 {
                    self.emit(ShellEvent::VaultChanged {
                        vault_path,
                        reason: VaultChangeReason::Pages,
                    });
                }
                reply::<rpc_method::BasesSaveCells>(method, result)
            }
            "properties.list" => {
                let fs = Arc::clone(&self.fs);
                let open = self.require_vault()?;
                reply::<rpc_method::PropertiesList>(
                    method,
                    list_vault_properties(fs.as_ref(), &open.vault, &open.index),
                )
            }
            "properties.manage" => {
                let p: PropertiesManageParams =
                    parse_params::<rpc_method::PropertiesManage>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let (result, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let res =
                        manage_vault_properties(fs.as_ref(), &mut open.vault, &mut open.index, &p)?;
                    (res, open.vault.root_path().to_string())
                };
                if result.modified_pages > 0 {
                    self.emit(ShellEvent::VaultChanged {
                        vault_path,
                        reason: VaultChangeReason::Pages,
                    });
                }
                reply::<rpc_method::PropertiesManage>(method, result)
            }
            "bookmarks.list" => {
                let fs = Arc::clone(&self.fs);
                let lang = self.settings.language;
                let open = self.require_vault()?;
                reply::<rpc_method::BookmarksList>(
                    method,
                    list_bookmarks(fs.as_ref(), &open.vault, lang)?,
                )
            }
            "bookmarks.save" => {
                let p: BookmarksSaveParams =
                    parse_params::<rpc_method::BookmarksSave>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let lang = self.settings.language;
                let open = self.require_vault()?;
                reply::<rpc_method::BookmarksSave>(
                    method,
                    save_bookmarks(fs.as_ref(), &open.vault, &p, lang)?,
                )
            }
            "page.merge" => {
                let p: PageMergeParams = parse_params::<rpc_method::PageMerge>(method, params)?;
                let src_norm = paths::normalize(&p.source_page_id);
                let (target_id, updated_links, deleted_source, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let (t, u, d) = merge_pages_in_vault(
                        self.fs.as_ref(),
                        &mut open.vault,
                        &mut open.index,
                        &p,
                    )?;
                    // The merged-away page lives on in the target: its favourite follows it there,
                    // as on a rename, rather than pointing at the trash.
                    if d && open.favorites.remove(&src_norm) {
                        save_favorite(&mut open.vault, &src_norm, false);
                        if open.favorites.insert(t.clone()) {
                            save_favorite(&mut open.vault, &t, true);
                        }
                    }
                    (t, u, d, open.vault.root_path().to_string())
                };
                if deleted_source {
                    self.sessions.remove(&src_norm);
                }
                self.sessions.remove(&target_id);
                let target_page = self.page_read(&target_id)?;
                if deleted_source {
                    self.merge_tabs_into(&src_norm, &target_id, &target_page.title);
                }
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
                reply::<rpc_method::PageMerge>(
                    method,
                    PageMergeResult {
                        target_page,
                        updated_links,
                        deleted_source,
                    },
                )
            }
            "page.extract" => {
                let p: PageExtractParams = parse_params::<rpc_method::PageExtract>(method, params)?;
                let (source_id, created_id, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let title = p.title.trim();
                    if !title.is_empty() {
                        let folder = p.folder_id.as_deref().map(paths::normalize);
                        let plan = planned_page(&mut open.vault, title, folder.as_deref());
                        if plan.existing && is_encrypted_note_path(&plan.path) {
                            return Err(RpcError::invalid_params(format!(
                                "Cannot extract to '{title}': encrypted page already exists ({})",
                                plan.path
                            )));
                        }
                        if !plan.wanted.is_empty() {
                            let plain_base = open.vault.existing_case(&plan.wanted);
                            let next_plain = paths::unique_path(&plain_base, |candidate| {
                                let spelled = open.vault.existing_case(candidate);
                                open.vault.exists(&spelled)
                                    || open
                                        .vault
                                        .fs()
                                        .metadata(&open.vault.absolute_path(&spelled))
                                        .is_some()
                            });
                            if let Some(enc) = encrypted_page_at(&mut open.vault, &next_plain) {
                                return Err(RpcError::invalid_params(format!(
                                    "Cannot extract to '{title}': encrypted page already exists ({enc})"
                                )));
                            }
                        }
                    }
                    let (s, c) = extract_selection_in_vault(&mut open.vault, &mut open.index, &p)?;
                    (s, c, open.vault.root_path().to_string())
                };
                self.sessions.remove(&source_id);
                let source_page = self.page_read(&source_id)?;
                let created_page = self.page_read(&created_id)?;
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
                reply::<rpc_method::PageExtract>(
                    method,
                    PageExtractResult {
                        source_page,
                        created_page,
                    },
                )
            }
            "page.createUnique" => {
                let p: PageCreateUniqueParams =
                    parse_optional_params::<rpc_method::PageCreateUnique>(method, params)?;
                let now = self.clock.now_local();
                let fs = Arc::clone(&self.fs);
                let (created_path, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let path = create_unique_note_path(
                        fs.as_ref(),
                        &mut open.vault,
                        &mut open.index,
                        now,
                        p.title_suffix.as_deref(),
                        p.folder.as_deref(),
                        p.template_path.as_deref(),
                    )?;
                    (path, open.vault.root_path().to_string())
                };
                let page = self.page_read(&created_path)?;
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
                reply::<rpc_method::PageCreateUnique>(method, page)
            }
            "page.random" => {
                let p: PageRandomParams =
                    parse_optional_params::<rpc_method::PageRandom>(method, params)?;
                self.id_counter = self.id_counter.wrapping_add(1);
                let seed = self
                    .clock
                    .monotonic_ms()
                    .wrapping_add(self.id_counter.wrapping_mul(2_654_435_761));
                let open = self.require_vault()?;
                reply::<rpc_method::PageRandom>(method, pick_random_page(&open.index, &p, seed))
            }
            "page.linkMention" => {
                let p: PageLinkMentionParams =
                    parse_params::<rpc_method::PageLinkMention>(method, params)?;
                let (result, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let res = link_unlinked_mention(&mut open.vault, &mut open.index, &p)?;
                    (res, open.vault.root_path().to_string())
                };
                if result.linked {
                    self.sessions.remove(&result.source_page_id);
                    self.emit(ShellEvent::VaultChanged {
                        vault_path,
                        reason: VaultChangeReason::Pages,
                    });
                }
                reply::<rpc_method::PageLinkMention>(method, result)
            }
            "page.saveAttachment" => {
                let p: PageSaveAttachmentParams =
                    parse_params::<rpc_method::PageSaveAttachment>(method, params)?;
                if let Some(page) = &p.for_page_id {
                    self.page_text_for_write(&normalize_page_id(page)?)?;
                }
                if let Some(raw_folder) = p.folder_id.as_deref() {
                    let (root, resolved) = {
                        let open = self.require_vault()?;
                        (
                            open.vault.root_path().to_string(),
                            resolve_folder_path(raw_folder, open.vault.config())?,
                        )
                    };
                    if !resolved.is_empty() {
                        validate_no_symlink_components(self.fs.as_ref(), &root, &resolved)?;
                    }
                }
                let fs = Arc::clone(&self.fs);
                let (result, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let res =
                        save_base64_attachment(fs.as_ref(), &mut open.vault, &mut open.index, &p)?;
                    (res, open.vault.root_path().to_string())
                };
                if let Some(pid) = &p.page_id {
                    self.sessions.remove(&paths::normalize(pid));
                }
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
                reply::<rpc_method::PageSaveAttachment>(method, result)
            }
            "templates.insert" => {
                let p: TemplatesInsertParams =
                    parse_params::<rpc_method::TemplatesInsert>(method, params)?;
                reply::<rpc_method::TemplatesInsert>(method, self.templates_insert_with_vars(&p)?)
            }
            "snippets.list" => {
                let fs = Arc::clone(&self.fs);
                let open = self.require_vault()?;
                reply::<rpc_method::SnippetsList>(method, list_snippets(fs.as_ref(), &open.vault))
            }
            "snippets.save" => {
                let p: SnippetsSaveParams =
                    parse_params::<rpc_method::SnippetsSave>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let open = self.require_vault()?;
                reply::<rpc_method::SnippetsSave>(
                    method,
                    save_snippet(fs.as_ref(), &open.vault, &p)?,
                )
            }
            "snippets.toggle" => {
                let p: SnippetsToggleParams =
                    parse_params::<rpc_method::SnippetsToggle>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let open = self.require_vault()?;
                reply::<rpc_method::SnippetsToggle>(
                    method,
                    toggle_snippet(fs.as_ref(), &open.vault, &p)?,
                )
            }
            "snippets.delete" => {
                let p: SnippetsDeleteParams =
                    parse_params::<rpc_method::SnippetsDelete>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let open = self.require_vault()?;
                reply::<rpc_method::SnippetsDelete>(
                    method,
                    delete_snippet(fs.as_ref(), &open.vault, &p)?,
                )
            }
            "hotkeys.list" => {
                let fs = Arc::clone(&self.fs);
                let open = self.require_vault()?;
                reply::<rpc_method::HotkeysList>(method, list_hotkeys(fs.as_ref(), &open.vault))
            }
            "hotkeys.set" => {
                let p: HotkeysSetParams = parse_params::<rpc_method::HotkeysSet>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let open = self.require_vault()?;
                reply::<rpc_method::HotkeysSet>(method, set_hotkey(fs.as_ref(), &open.vault, &p)?)
            }
            "hotkeys.resetAll" => {
                let fs = Arc::clone(&self.fs);
                let open = self.require_vault()?;
                reply::<rpc_method::HotkeysResetAll>(
                    method,
                    reset_all_hotkeys(fs.as_ref(), &open.vault)?,
                )
            }
            "workspaces.list" => {
                let fs = Arc::clone(&self.fs);
                let open = self.require_vault()?;
                reply::<rpc_method::WorkspacesList>(
                    method,
                    list_workspaces(fs.as_ref(), &open.vault),
                )
            }
            "workspaces.save" => {
                let p: WorkspacesSaveParams =
                    parse_params::<rpc_method::WorkspacesSave>(method, params)?;
                let now = self.clock.now_local();
                let fs = Arc::clone(&self.fs);
                let open = self.require_vault()?;
                reply::<rpc_method::WorkspacesSave>(
                    method,
                    save_workspace(fs.as_ref(), &open.vault, &p, now)?,
                )
            }
            "graph.saveConfig" => {
                let p: GraphSaveConfigParams =
                    parse_params::<rpc_method::GraphSaveConfig>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let open = self.require_vault()?;
                reply::<rpc_method::GraphSaveConfig>(
                    method,
                    save_graph_config(fs.as_ref(), &open.vault, &p.config)?,
                )
            }
            "format.convert" => {
                let p: FormatConvertParams =
                    parse_optional_params::<rpc_method::FormatConvert>(method, params)?;
                let (result, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let res = convert_vault_format(&mut open.vault, &mut open.index, &p)?;
                    (res, open.vault.root_path().to_string())
                };
                if !result.dry_run && result.modified_pages > 0 {
                    self.sessions.clear();
                    self.emit(ShellEvent::VaultChanged {
                        vault_path,
                        reason: VaultChangeReason::Pages,
                    });
                }
                reply::<rpc_method::FormatConvert>(method, result)
            }
            "tabs.pin" => {
                let p: TabsPinParams = parse_params::<rpc_method::TabsPin>(method, params)?;
                reply::<rpc_method::TabsPin>(method, self.tabs_pin(&p.tab_id, p.pinned))
            }
            "backups.restore" => {
                let p: BackupsRestoreParams =
                    parse_params::<rpc_method::BackupsRestore>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let backups_override = self.backups_folder.clone();
                let (result, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let folder = effective_backups_folder(&open.vault, backups_override.as_deref());
                    let res = restore_vault_backup(
                        fs.as_ref(),
                        &mut open.vault,
                        &mut open.index,
                        &folder,
                        &p,
                    )?;
                    (res, open.vault.root_path().to_string())
                };
                if !result.dry_run {
                    self.sessions.clear();
                    self.reload_spell_dictionary();
                    self.emit(ShellEvent::VaultChanged {
                        vault_path,
                        reason: VaultChangeReason::Pages,
                    });
                }
                reply::<rpc_method::BackupsRestore>(method, result)
            }
            "backups.saveConfig" => {
                let p: BackupsSaveConfigParams =
                    parse_params::<rpc_method::BackupsSaveConfig>(method, params)?;
                {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    update_backup_config(&mut open.vault, &p)?;
                }
                reply::<rpc_method::BackupsSaveConfig>(method, self.backups_list())
            }
            "backups.delete" => {
                let p: BackupsDeleteParams =
                    parse_params::<rpc_method::BackupsDelete>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let backups_override = self.backups_folder.clone();
                let open = self.open.as_ref().ok_or_else(RpcError::vault_not_open)?;
                let folder = effective_backups_folder(&open.vault, backups_override.as_deref());
                reply::<rpc_method::BackupsDelete>(
                    method,
                    delete_vault_backup(
                        fs.as_ref(),
                        &open.vault,
                        &folder,
                        &open.name,
                        &p.backup_name,
                    )?,
                )
            }
            "backups.runScheduled" => {
                reply::<rpc_method::BackupsRunScheduled>(method, self.backups_run_scheduled()?)
            }
            "backups.restoreFromFile" => {
                let p: BackupsRestoreFromFileParams =
                    parse_params::<rpc_method::BackupsRestoreFromFile>(method, params)?;
                let dry_run = p.dry_run.unwrap_or(false);
                let safety_backup_name = if !dry_run && p.create_safety_backup.unwrap_or(true) {
                    self.backups_create()
                        .ok()
                        .and_then(|r| r.backup.map(|b| b.name))
                } else {
                    None
                };
                let fs = Arc::clone(&self.fs);
                let (result, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let res = restore_vault_backup_from_file(
                        fs.as_ref(),
                        &mut open.vault,
                        &mut open.index,
                        &p,
                        safety_backup_name,
                    )?;
                    (res, open.vault.root_path().to_string())
                };
                if !result.dry_run {
                    self.sessions.clear();
                    self.reload_spell_dictionary();
                    self.emit(ShellEvent::VaultChanged {
                        vault_path,
                        reason: VaultChangeReason::Pages,
                    });
                }
                reply::<rpc_method::BackupsRestoreFromFile>(method, result)
            }
            "qr.encode" => {
                let p: QrEncodeParams = parse_params::<rpc_method::QrEncode>(method, params)?;
                reply::<rpc_method::QrEncode>(method, crate::io_bridge::encode_arbitrary_qr(&p)?)
            }
            "qr.receive" => {
                let p: QrReceiveParams = parse_params::<rpc_method::QrReceive>(method, params)?;
                let ctx = self.planning_context();
                let mut notes = self.open_notes()?;
                let vault_path = notes.vault.root_path().to_string();
                let result = crate::io_bridge::receive_qr_into_vault(&mut notes, &p, &ctx)?;
                let warning = notes.warning;
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
                self.warn(warning);
                reply::<rpc_method::QrReceive>(method, result)
            }
            "io.analyzeCsv" => {
                let p: IoAnalyzeCsvParams =
                    parse_params::<rpc_method::IoAnalyzeCsv>(method, params)?;
                reply::<rpc_method::IoAnalyzeCsv>(
                    method,
                    crate::io_bridge::analyze_csv_memory(&p, &self.time_zone)?,
                )
            }
            "io.importFiles" => {
                let p: IoImportFilesParams =
                    parse_params::<rpc_method::IoImportFiles>(method, params)?;
                let tz = self.time_zone.clone();
                let (result, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let res = crate::io_bridge::import_memory_files(
                        &mut open.vault,
                        &mut open.index,
                        &p,
                        &tz,
                    )?;
                    (res, open.vault.root_path().to_string())
                };
                if !result.dry_run && (result.imported_pages > 0 || result.imported_assets > 0) {
                    self.emit(ShellEvent::VaultChanged {
                        vault_path,
                        reason: VaultChangeReason::Pages,
                    });
                }
                reply::<rpc_method::IoImportFiles>(method, result)
            }
            "io.exportPage" => {
                let p: IoExportPageParams =
                    parse_params::<rpc_method::IoExportPage>(method, params)?;
                let now_local = self.clock.now_local();
                let tag_styles = crate::ext_overlay::overlay_tag_styles(
                    &self.current_extension_overlay(false).tag_styles,
                );
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::IoExportPage>(
                    method,
                    crate::io_bridge::export_single_page(
                        &mut open.vault,
                        &p,
                        now_local,
                        tag_styles,
                    )?,
                )
            }
            "spell.check" => {
                let p: SpellCheckParams = parse_params::<rpc_method::SpellCheck>(method, params)?;
                let open = self.open.as_ref().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::SpellCheck>(method, self.spell.check_text(&p, &open.index))
            }
            "spell.checkBatch" => {
                let p: SpellCheckBatchParams =
                    parse_params::<rpc_method::SpellCheckBatch>(method, params)?;
                let open = self.open.as_ref().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::SpellCheckBatch>(
                    method,
                    self.spell.check_batch(&p, &open.index)?,
                )
            }
            "spell.suggest" => match self.plan_spell_suggest(params)? {
                crate::SpellSuggestPlan::Ready(result) => {
                    reply::<rpc_method::SpellSuggest>(method, result)
                }
                crate::SpellSuggestPlan::Compute(job) => {
                    let suggestions = job.run();
                    self.finish_spell_suggest(job, suggestions)
                }
            },
            "spell.addWord" => {
                let p: SpellWordParams = parse_params::<rpc_method::SpellAddWord>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let res = self.spell.add_word(&mut open.vault, &p.word)?;
                self.bump_state_revision();
                reply::<rpc_method::SpellAddWord>(method, res)
            }
            "spell.ignoreWord" => {
                let p: SpellWordParams =
                    parse_params::<rpc_method::SpellIgnoreWord>(method, params)?;
                let res = self.spell.ignore_word(&p.word)?;
                self.bump_state_revision();
                reply::<rpc_method::SpellIgnoreWord>(method, res)
            }
            "spell.getConfig" => {
                reply::<rpc_method::SpellGetConfig>(method, self.spell.config_snapshot())
            }
            "spell.setConfig" => {
                let p: SpellSetConfigParams =
                    parse_optional_params::<rpc_method::SpellSetConfig>(method, params)?;
                let vault = self.open.as_mut().map(|o| &mut o.vault);
                let res = self.spell.set_config(&p, vault)?;
                self.bump_state_revision();
                reply::<rpc_method::SpellSetConfig>(method, res)
            }
            "writing.presets" => reply::<rpc_method::WritingPresets>(
                method,
                crate::spell_writing::get_writing_presets(),
            ),
            "writing.diff" => {
                let p: WritingDiffParams = parse_params::<rpc_method::WritingDiff>(method, params)?;
                reply::<rpc_method::WritingDiff>(
                    method,
                    crate::spell_writing::compute_writing_diff(&p),
                )
            }
            "writing.request" => {
                let p: WritingRunParams =
                    parse_params::<rpc_method::WritingRequest>(method, params)?;
                reply::<rpc_method::WritingRequest>(
                    method,
                    crate::spell_writing::writing_request(&p),
                )
            }
            "writing.finish" => {
                let p: WritingRunParams =
                    parse_params::<rpc_method::WritingFinish>(method, params)?;
                reply::<rpc_method::WritingFinish>(method, crate::spell_writing::writing_finish(&p))
            }
            "editor.blockRefs" => {
                let p: EditorBlocksParams =
                    parse_optional_params::<rpc_method::EditorBlockRefs>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::EditorBlockRefs>(
                    method,
                    crate::spell_writing::list_vault_block_refs(&mut open.vault, &open.index, &p),
                )
            }
            "editor.headings" => {
                let p: EditorHeadingsParams =
                    parse_optional_params::<rpc_method::EditorHeadings>(method, params)?;
                let open = self.open.as_ref().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::EditorHeadings>(
                    method,
                    crate::spell_writing::list_vault_headings(&open.vault, &open.index, &p),
                )
            }
            "editor.inputRule" => {
                let p: EditorInputRuleParams =
                    parse_params::<rpc_method::EditorInputRule>(method, params)?;
                let ext_rules = self
                    .current_extension_overlay(self.settings.dark)
                    .input_rules;
                reply::<rpc_method::EditorInputRule>(
                    method,
                    crate::spell_writing::evaluate_input_rule_with_extensions(&p, &ext_rules),
                )
            }
            "editor.pasteHtml" => {
                let p: EditorPasteHtmlParams =
                    parse_params::<rpc_method::EditorPasteHtml>(method, params)?;
                reply::<rpc_method::EditorPasteHtml>(method, crate::html_paste::paste_html(&p))
            }
            "table.mutate" => {
                let p: TableMutateParams = parse_params::<rpc_method::TableMutate>(method, params)?;
                let locale = self.settings.language.to_dates_locale();
                let today = Some(self.clock.now_local().date());
                let norm = normalize_page_id(&p.page_id)?;
                let (current_content, _) = self.page_text_for_write(&norm)?;
                let edit = crate::editor_views_m6b::mutate_markdown_table_with_options(
                    &current_content,
                    p.table_index,
                    &p.op,
                    locale,
                    today,
                )
                .map_err(|err| match err.code.as_str() {
                    "conflict" => {
                        RpcError::page_conflict(&p.page_id, &current_content, err.message)
                    }
                    _ => err,
                })?;
                let page = self.page_write(&PageWriteParams {
                    page_id: p.page_id.clone(),
                    content: edit.content,
                    title: None,
                    base_content: Some(current_content.clone()),
                    vault_path: None,
                })?;
                let rich_blocks = self.page_rich_blocks(&p.page_id)?;
                reply::<rpc_method::TableMutate>(
                    method,
                    TableMutateResult {
                        page,
                        rich_blocks,
                        draft_kept_beside: edit.draft_kept_beside,
                    },
                )
            }
            "table.exportCsv" => {
                let p: TableExportCsvParams =
                    parse_params::<rpc_method::TableExportCsv>(method, params)?;
                let locale = self.settings.language.to_dates_locale();
                let sep = p
                    .separator
                    .as_deref()
                    .and_then(|s| s.chars().next())
                    .unwrap_or(',');
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let content = open
                    .vault
                    .read_text(&p.page_id)
                    .ok_or_else(|| RpcError::not_found(format!("Page not found: {}", p.page_id)))?;
                reply::<rpc_method::TableExportCsv>(
                    method,
                    crate::editor_views_m6b::export_markdown_table_csv(
                        &content,
                        p.table_index,
                        locale,
                        sep,
                    )?,
                )
            }
            "journal.capture" => {
                // What the quick capture window, the tray and the palette take down: a date
                // phrase in the line makes it a task with a reminder or a due date.
                let p: JournalCaptureParams =
                    parse_params::<rpc_method::JournalCapture>(method, params)?;
                let result = self.quick_capture(&p.text)?;
                reply::<rpc_method::JournalCapture>(method, result)
            }
            "journal.dayContext" => {
                let p: JournalDayContextParams =
                    parse_optional_params::<rpc_method::JournalDayContext>(method, params)?;
                let now_local = self.clock.now_local();
                let language = self.settings.language;
                let include_missed = self.settings.reminders_enabled && self.settings.notify_missed;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::JournalDayContext>(
                    method,
                    crate::editor_views_m6b::build_journal_day_context_with_options(
                        &mut open.vault,
                        &open.index,
                        p.date.as_deref(),
                        now_local,
                        language,
                        include_missed,
                    ),
                )
            }
            "pages.listMeta" => {
                let p: PagesListMetaParams =
                    parse_optional_params::<rpc_method::PagesListMeta>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::PagesListMeta>(
                    method,
                    crate::editor_views_m6b::build_pages_list_meta(
                        &mut open.vault,
                        &open.index,
                        &open.favorites,
                        p.query.as_deref(),
                    ),
                )
            }
            "pages.bulkAction" => {
                let p: PagesBulkActionParams =
                    parse_params::<rpc_method::PagesBulkAction>(method, params)?;
                let mut affected = 0usize;
                let mut deleted_page_ids = Vec::new();
                match p.action {
                    PagesBulkActionKind::AddTag => {
                        let clean_tag = p
                            .tag
                            .as_deref()
                            .unwrap_or("")
                            .trim()
                            .trim_start_matches('#')
                            .trim()
                            .to_owned();
                        if clean_tag.is_empty() {
                            return Err(RpcError::invalid_params("Tag must not be empty"));
                        }
                        let clean_key = brulion_util::unicode::to_lower(
                            &brulion_util::unicode::nfc(&clean_tag),
                        );
                        for pid in &p.page_ids {
                            if is_encrypted_note_path(pid) {
                                continue;
                            }
                            let existing_and_mode = {
                                let open =
                                    self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                                let dialect = dialect_config(open.vault.config());
                                let is_journal = journal_date_from_path(pid, &dialect).is_some();
                                open.vault.read_text(pid).map(|body| {
                                    let mode = resolve_note_mode(&body, is_journal, &dialect).mode;
                                    (body, mode)
                                })
                            };
                            if let Some((body, mode)) = existing_and_mode {
                                let already_has_tag =
                                    brulion_markdown::find_note_tags(&body).iter().any(|t| {
                                        brulion_util::unicode::to_lower(
                                            &brulion_util::unicode::nfc(&t.name),
                                        ) == clean_key
                                    });
                                if !already_has_tag {
                                    let marker = format!("#{clean_tag}");
                                    let trimmed = body.trim_end();
                                    let next = match mode {
                                        brulion_markdown::NoteMode::Outline => {
                                            if trimmed.is_empty() {
                                                format!("- {marker}\n")
                                            } else {
                                                format!("{trimmed}\n- {marker}\n")
                                            }
                                        }
                                        brulion_markdown::NoteMode::Document => {
                                            if trimmed.is_empty() {
                                                format!("{marker}\n")
                                            } else {
                                                format!("{trimmed}\n\n{marker}\n")
                                            }
                                        }
                                    };
                                    self.page_write(&PageWriteParams {
                                        page_id: pid.clone(),
                                        content: next,
                                        title: None,
                                        base_content: None,
                                        vault_path: None,
                                    })?;
                                    affected += 1;
                                }
                            }
                        }
                    }
                    PagesBulkActionKind::Favorite | PagesBulkActionKind::Unfavorite => {
                        let want = matches!(p.action, PagesBulkActionKind::Favorite);
                        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                        for pid in &p.page_ids {
                            let norm = brulion_util::paths::normalize(pid);
                            let changed = if want {
                                open.favorites.insert(norm.clone())
                            } else {
                                open.favorites.remove(&norm)
                            };
                            if changed {
                                save_favorite(&mut open.vault, &norm, want);
                                affected += 1;
                            }
                        }
                    }
                    PagesBulkActionKind::Delete => {
                        let mut deleted = Vec::new();
                        for pid in p.page_ids {
                            if let Ok(page) = self.trash_page(&pid) {
                                affected += 1;
                                if page.deleted {
                                    deleted.push(page.page_id);
                                    deleted_page_ids.push(pid);
                                }
                            }
                        }
                        self.follow_deleted_pages(&deleted)?;
                    }
                }
                reply::<rpc_method::PagesBulkAction>(
                    method,
                    PagesBulkActionResult {
                        affected,
                        deleted_page_ids,
                        message: format!("Updated {affected} pages"),
                    },
                )
            }
            "tags.rename" => {
                let p: TagsRenameParams = parse_params::<rpc_method::TagsRename>(method, params)?;
                let (updated_pages, replacements, tags, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let (updated_pages, replacements) = crate::editor_views_m6b::rename_vault_tag(
                        &mut open.vault,
                        &mut open.index,
                        &p.old_tag,
                        &p.new_tag,
                    )?;
                    open.sync_events();
                    open.index.flush_search();
                    for (path, session) in &mut self.sessions {
                        if let Some(fresh) = open.vault.read_text(path) {
                            session.sync_from_source(&fresh);
                        }
                    }
                    let tags = build_tags_list(&open.index).tags;
                    (
                        updated_pages,
                        replacements,
                        tags,
                        open.vault.root_path().to_string(),
                    )
                };
                if updated_pages > 0 {
                    self.emit(ShellEvent::VaultChanged {
                        vault_path,
                        reason: VaultChangeReason::Pages,
                    });
                }
                reply::<rpc_method::TagsRename>(
                    method,
                    TagsRenameResult {
                        updated_pages,
                        replacements,
                        tags,
                    },
                )
            }
            "tags.blocks" => {
                let p: TagsBlocksParams = parse_params::<rpc_method::TagsBlocks>(method, params)?;
                let open = self.require_vault()?;
                reply::<rpc_method::TagsBlocks>(
                    method,
                    crate::editor_views_m6b::list_tag_blocks(
                        &open.index,
                        &p.tag,
                        p.limit.unwrap_or(50),
                        p.offset.unwrap_or(0),
                    ),
                )
            }
            "search.savedList" => {
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::SearchSavedList>(
                    method,
                    crate::editor_views_m6b::load_saved_searches(&mut open.vault),
                )
            }
            "search.save" => {
                let p: SearchSaveParams = parse_params::<rpc_method::SearchSave>(method, params)?;
                let today_iso = brulion_dates::iso_date(self.clock.now_local().date());
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::SearchSave>(
                    method,
                    crate::editor_views_m6b::save_saved_search(&mut open.vault, &p, &today_iso)?,
                )
            }
            "search.delete" => {
                let p: SearchDeleteParams =
                    parse_params::<rpc_method::SearchDelete>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::SearchDelete>(
                    method,
                    crate::editor_views_m6b::delete_saved_search(&mut open.vault, &p.id)?,
                )
            }
            "vault.getConfig" => {
                let fs = Arc::clone(&self.fs);
                let today = self.clock.now_local().date();
                let open = self.require_vault()?;
                reply::<rpc_method::VaultGetConfig>(
                    method,
                    get_vault_config(fs.as_ref(), &open.vault, today),
                )
            }
            "vault.setConfig" => {
                let p: VaultConfigPatch =
                    parse_params::<rpc_method::VaultSetConfig>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let today = self.clock.now_local().date();
                let (result, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let dto = set_vault_config(fs.as_ref(), &mut open.vault, &p, today)?;
                    open.sync_events();
                    (dto, open.vault.root_path().to_string())
                };
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
                reply::<rpc_method::VaultSetConfig>(method, result)
            }
            "layout.get" => {
                let fs = Arc::clone(&self.fs);
                let vault = self.open.as_ref().map(|o| &o.vault);
                let vault_root = vault.map(|v| v.root_path());
                let mut layout = get_ui_layout(fs.as_ref(), vault);
                filter_layout_for_extensions(
                    &mut layout,
                    &self.extension_enabled,
                    vault_root,
                    self.platform,
                );
                reply::<rpc_method::LayoutGet>(method, layout)
            }
            "layout.set" => {
                let p: UiLayoutPatch = parse_params::<rpc_method::LayoutSet>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let vault = self.open.as_ref().map(|o| &o.vault);
                let vault_root = vault.map(|v| v.root_path());
                let mut layout = set_ui_layout(fs.as_ref(), vault, &p)?;
                filter_layout_for_extensions(
                    &mut layout,
                    &self.extension_enabled,
                    vault_root,
                    self.platform,
                );
                reply::<rpc_method::LayoutSet>(method, layout)
            }
            "layout.reset" => {
                let fs = Arc::clone(&self.fs);
                let vault = self.open.as_ref().map(|o| &o.vault);
                let vault_root = vault.map(|v| v.root_path());
                let mut layout = reset_ui_layout(fs.as_ref(), vault)?;
                filter_layout_for_extensions(
                    &mut layout,
                    &self.extension_enabled,
                    vault_root,
                    self.platform,
                );
                reply::<rpc_method::LayoutReset>(method, layout)
            }
            "media.modelsStatus" => {
                let fs = Arc::clone(&self.fs);
                let vault = self.open.as_ref().map(|o| &o.vault);
                let index = self.open.as_ref().map(|o| &o.index);
                reply::<rpc_method::MediaModelsStatus>(
                    method,
                    media_models_status(fs.as_ref(), vault, index, &self.settings),
                )
            }
            "media.modelAction" => {
                let p: MediaModelActionParams =
                    parse_params::<rpc_method::MediaModelAction>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let vault = self.open.as_ref().map(|o| &o.vault);
                let index = self.open.as_ref().map(|o| &o.index);
                reply::<rpc_method::MediaModelAction>(
                    method,
                    media_model_action(fs.as_ref(), vault, index, &self.settings, &p)?,
                )
            }
            "widgets.snapshot" => {
                let p: WidgetsSnapshotParams =
                    parse_optional_params::<rpc_method::WidgetsSnapshot>(method, params)?;
                let now = self.clock.now_local();
                let is_locked = self.lock_status().locked;
                if is_locked && p.locked != Some(true) {
                    return Err(locked_error());
                }
                let settings = self.settings.clone();
                let res = if let Some(open) = self.open.as_mut() {
                    build_widget_snapshot(
                        Some(&mut open.vault),
                        Some(&mut open.index),
                        &open.name,
                        &open.favorites,
                        is_locked,
                        &settings,
                        now,
                        &p,
                    )
                } else {
                    let empty_favs = HashSet::new();
                    build_widget_snapshot(
                        None,
                        None,
                        "",
                        &empty_favs,
                        is_locked,
                        &settings,
                        now,
                        &p,
                    )
                };
                reply::<rpc_method::WidgetsSnapshot>(method, res)
            }
            "widgets.applyInbox" => {
                let p: WidgetsApplyInboxParams =
                    parse_optional_params::<rpc_method::WidgetsApplyInbox>(method, params)?;
                let ctx = self.planning_context();
                let (res, vault_path, warning) = {
                    let mut notes = self.open_notes()?;
                    let r = apply_widget_inbox(&mut notes, &ctx, &p)?;
                    notes.sync_events();
                    (r, notes.vault.root_path().to_string(), notes.warning)
                };
                self.warn(warning);
                if !res.modified_paths.is_empty() {
                    self.emit(ShellEvent::VaultChanged {
                        vault_path,
                        reason: VaultChangeReason::Pages,
                    });
                }
                reply::<rpc_method::WidgetsApplyInbox>(method, res)
            }
            "reminders.snooze" => {
                let p: RemindersSnoozeParams =
                    parse_params::<rpc_method::RemindersSnooze>(method, params)?;
                let snoozed = self.snooze_reminder_at(&p.page_id, p.line, p.minutes)?;
                reply::<rpc_method::RemindersSnooze>(method, RemindersSnoozeResult { snoozed })
            }
            "reminders.dismissMissed" => {
                let p: RemindersDismissMissedParams =
                    parse_optional_params::<rpc_method::RemindersDismissMissed>(method, params)?;
                let now_local = self.clock.now_local();
                let language = self.settings.language;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let dismissed = crate::editor_views_m6b::dismiss_journal_missed_reminders(
                    &mut open.vault,
                    &open.index,
                    now_local,
                    language,
                    p.id.as_deref(),
                    p.ids.as_deref(),
                );
                reply::<rpc_method::RemindersDismissMissed>(
                    method,
                    RemindersDismissMissedResult { dismissed },
                )
            }
            _ => Err(RpcError::unknown_method(method)),
        }
    }

    /// Dispatch a JSON-RPC request from a raw JSON string and serialize the result back to JSON
    /// (used directly by `brulion-wasm` and string-framed transports).
    pub fn handle_rpc_json(&mut self, method: &str, params_json: &str) -> Result<String, RpcError> {
        let trimmed = params_json.trim();
        let params = if trimmed.is_empty() {
            JsonValue::Object(serde_json::Map::new())
        } else {
            serde_json::from_str::<JsonValue>(trimmed)
                .map_err(|e| RpcError::invalid_params(format!("Malformed JSON params: {e}")))?
        };
        let result = self.handle_rpc(method, params)?;
        serde_json::to_string(&result)
            .map_err(|e| RpcError::internal(format!("Failed to serialize RPC response: {e}")))
    }

    // ---- Internal handlers ----------------------------------------------------------------------

    fn mount_vault(
        &mut self,
        clean_path: &str,
        explicit_name: Option<String>,
        reason: VaultChangeReason,
        record_recent: bool,
    ) -> Result<VaultStatus, RpcError> {
        self.sync_translator();
        let vault_clock: Arc<dyn VaultClock> = Arc::new(HostVaultClock {
            clock: Arc::clone(&self.clock),
            time_zone: self.time_zone.clone(),
        });
        let state_dir =
            resolve_device_state_dir(self.fs.as_ref(), self.device_state.as_ref(), clean_path);
        // The notebook open now writes its device state first (every request saved its own
        // changes already: this is for a save that failed, tried once more and reported): the
        // vault made below reads that file before the old one is dropped — the same notebook
        // opened again (or its state dir shared) would come back without the last settings.
        let _ = self.persist_device_store(SaveTrigger::Forced);
        // The same notebook loaded again (its files changed under the app) hands the unsaved
        // state of its index cache to the new keeper; another notebook's is written now.
        let reloaded = self
            .open
            .as_ref()
            .is_some_and(|prev| same_root_path(prev.vault.root_path(), clean_path));
        let carried_save = if reloaded {
            self.open
                .as_ref()
                .and_then(|prev| prev.index_cache.as_ref())
                .map(IndexCacheState::carry)
        } else {
            let _ = self.save_index_cache();
            None
        };
        // What an earlier version left in the notebook's own `.brulion/state` moves to the
        // device state folder before anything is read from it (a no-op when that is the folder).
        for problem in adopt_notebook_state(&self.fs, &vault_clock, clean_path, &state_dir) {
            log::warn!("device state left in the notebook: {problem}");
        }
        let mut vault = Vault::new(clean_path, &state_dir, Arc::clone(&self.fs), vault_clock);
        vault.open().map_err(RpcError::io)?;
        // What the open notebook's store could not write (its save failed above) is not lost
        // with it: kept by its file, and given to the new store when that is the same file (the
        // notebook loaded again, or opened again later), with the state of its saves.
        if let Some(prev) = self.open.as_mut() {
            let saves = std::mem::take(&mut prev.store_saves);
            let root = prev.vault.root_path().to_string();
            self.parked_stores.park(prev.vault.store(), saves, &root);
        }
        let store_saves = self.parked_stores.unpark(vault.store());
        restore_vault_prefs_on_mount(self.fs.as_ref(), &mut vault);
        if let Some(history) = vault.history() {
            history.set_policy(HistoryPolicy {
                throttle_seconds: 0,
                ..HistoryPolicy::default()
            });
        }

        // Notes the index cache holds unchanged are not parsed again (docs/PERFORMANCE.md "Cold
        // start: the index cache"); without a cache every note is.
        let cache_path = index_cache_path(&state_dir);
        let (index, index_load) = load_index(
            &mut vault,
            &self.time_zone,
            self.index_cache
                .as_ref()
                .map(|config| (config, cache_path.as_str())),
            &self.index_load_workers,
        );
        let index_cache = self.index_cache.as_ref().map(|config| {
            IndexCacheState::new(
                config,
                &cache_path,
                &self.time_zone,
                &index,
                &index_load,
                self.clock.monotonic_ms(),
                carried_save,
            )
        });
        // Without the host's threads the full-text index is not built here: it was about a
        // quarter of opening a notebook (a cold start waits for this). The cache's full-text
        // section is taken as it is; a search builds what is missing on the spot, and the host
        // builds the rest in small steps once the app is up (`warm_search_index`). With them the
        // workers prepared the documents beside the notes and they were adopted with them.

        let favorites = brulion_notebook::load_favorites(&vault);
        let root_path = vault.root_path().to_string();
        let name = explicit_name
            .or_else(|| {
                self.recent_vaults
                    .iter()
                    .find(|v| same_root_path(&v.path, &root_path))
                    .map(|v| v.name.clone())
                    .filter(|n| !n.trim().is_empty())
            })
            .unwrap_or_else(|| vault_display_name(&root_path));

        let same_vault_refresh = self
            .open
            .as_ref()
            .is_some_and(|prev| same_root_path(prev.vault.root_path(), &root_path));
        let mono_now = self.mono_now();

        // A refresh of the same notebook (files changed by another program) keeps the pages'
        // editor sessions: each is brought up to its file when next used (`sync_from_source`),
        // so the blocks the change left alone keep their ids — the block being typed into stays
        // open with what was typed — and their folds and undo history stay.
        if !same_vault_refresh {
            self.sessions.clear();
            self.unwritten.clear();
            self.replace_undo = None;
            self.recent_command_ids.clear();
            self.vim_session = VimSession::new();
            self.vim_holds_encrypted_text = false;
            self.vim_command_line_active = false;
            self.ext_runtime.clear_vault_caches();
            self.active_theme_path = None;
            self.active_theme_layer = None;
            self.runtime_notifications.clear();
            self.read_notification_ids.clear();
            let default_tab = default_journal_tab(self.settings.language);
            self.active_tab_id = default_tab.id.clone();
            self.tabs = vec![default_tab];
        }
        let is_docs = is_docs_vault_path(&self.docs_base_dir, &root_path);
        if record_recent && !is_docs {
            self.record_recent_vault(&name, &root_path);
        }
        if !is_docs {
            self.previous_user_vault = Some(root_path.clone());
        }

        let carried_stats = if same_vault_refresh {
            self.open
                .as_mut()
                .map(|prev| std::mem::take(&mut prev.stats_cache).carry_across_reload())
                .unwrap_or_default()
        } else {
            VaultStatsCache::default()
        };

        // The attachments' index stays over a reload of the same notebook: the next search
        // compares it with the files anyway.
        let attachments = if same_vault_refresh {
            self.open.as_mut().and_then(|prev| prev.attachments.take())
        } else {
            None
        };

        self.spell
            .load_from_vault(&mut vault, self.settings.language);
        self.open = Some(OpenVault {
            vault,
            index,
            stats_cache: carried_stats,
            name,
            favorites,
            index_load,
            index_cache,
            threads_changed: false,
            attachments,
            store_saves,
        });
        let held = self.security.windows_hold_secrets();
        self.security
            .on_vault_mounted(self.fs.as_ref(), &state_dir, mono_now, same_vault_refresh);
        self.notebook_secrets_gone(held);
        let (disk_threads, files) = self.load_persisted_agent_threads(&root_path);
        if same_vault_refresh {
            self.merge_refreshed_agent_threads(disk_threads, files);
        } else {
            self.agent_threads = disk_threads;
            self.agent_thread_files = files;
        }
        let conflicts_before = self.sync_status.conflict_count;
        self.refresh_conflict_count();
        let ext_rev = self.ext_runtime.bump_revision();
        self.emit(ShellEvent::VaultChanged {
            vault_path: root_path,
            reason,
        });
        self.emit(ShellEvent::ExtensionsChanged { revision: ext_rev });
        // A notebook opened anew has its conflicts read with everything else of it.
        if same_vault_refresh && (conflicts_before > 0 || self.sync_status.conflict_count > 0) {
            self.emit(ShellEvent::SyncStatus {
                status: self.sync_status.clone(),
            });
        }

        Ok(self.vault_status())
    }

    fn bootstrap(&mut self) -> BootstrapResult {
        self.sync_translator();
        let (vault_path, vault_name) = match &self.open {
            Some(open) => (open.vault.root_path().to_string(), open.name.clone()),
            None => (String::new(), String::new()),
        };
        let in_docs = self.is_in_docs_vault();
        let today = self.clock.now_local().date();
        let is_today_encrypted = self
            .open
            .as_mut()
            .is_some_and(|open| matches!(day_note(&mut open.vault, today), DayNote::Encrypted(_)));
        let mut theme_css_vars = compute_css_variables_full(
            self.settings.dark,
            self.settings.new_look,
            &self.settings.light_surface,
            &self.settings.dark_surface,
            self.settings.accent,
            &self.settings.custom_accent,
            self.active_theme_layer.as_ref(),
        );
        if !self.security.is_locked() {
            let overlay = self.current_extension_overlay(self.settings.dark);
            for (k, v) in overlay.theme_vars {
                theme_css_vars.insert(k, v);
            }
        }
        BootstrapResult {
            platform: self.platform,
            language: self.settings.language,
            theme_css_vars,
            dark: self.settings.dark,
            new_look: self.settings.new_look,
            accent: self.settings.accent,
            outline_style: self.settings.outline_style,
            reduce_motion: self.settings.reduce_motion,
            theme_mode: self.settings.theme_mode,
            custom_accent: self.settings.custom_accent.clone(),
            light_surface: self.settings.light_surface.clone(),
            dark_surface: self.settings.dark_surface.clone(),
            interface_scale: self.settings.interface_scale,
            density: self.settings.density,
            ui_font: self.settings.ui_font.clone(),
            reading_font: self.settings.reading_font.clone(),
            mono_font: self.settings.mono_font.clone(),
            vault_path,
            vault_name,
            recent_vaults: self.recent_vaults_with_availability(),
            is_docs_vault: in_docs.then_some(true),
            previous_vault_path: in_docs.then(|| self.previous_user_vault.clone()).flatten(),
            today_encrypted: is_today_encrypted.then_some(true),
        }
    }

    fn vault_status(&self) -> VaultStatus {
        let in_docs = self.is_in_docs_vault();
        match &self.open {
            Some(open) => {
                let encrypted_count = open
                    .vault
                    .files()
                    .iter()
                    .filter(|f| is_encrypted_note_path(&f.path))
                    .count();
                VaultStatus {
                    open: true,
                    path: open.vault.root_path().to_string(),
                    name: open.name.clone(),
                    page_count: open.vault.markdown_files().len() + encrypted_count,
                    recent_vaults: self.recent_vaults_with_availability(),
                    is_docs_vault: in_docs.then_some(true),
                    previous_vault_path: in_docs
                        .then(|| self.previous_user_vault.clone())
                        .flatten(),
                }
            }
            None => VaultStatus {
                open: false,
                path: String::new(),
                name: String::new(),
                page_count: 0,
                recent_vaults: self.recent_vaults_with_availability(),
                is_docs_vault: None,
                previous_vault_path: None,
            },
        }
    }

    fn set_appearance(&mut self, params: &AppearanceParams) -> crate::protocol::ThemeResponse {
        if let Some(mode) = params.theme_mode {
            self.settings.theme_mode = mode;
            match mode {
                ThemeMode::Light => self.settings.dark = false,
                ThemeMode::Dark => self.settings.dark = true,
                ThemeMode::System => {
                    if let Some(dark) = params.dark {
                        self.settings.dark = dark;
                    }
                }
            }
        } else if let Some(dark) = params.dark {
            self.settings.dark = dark;
            self.settings.theme_mode = if dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            };
        }
        if let Some(light_surface) = params.light_surface.as_deref() {
            self.settings.light_surface = normalize_light_surface(light_surface);
            if !self.settings.dark {
                self.settings.new_look = self.settings.light_surface == "papier2";
            }
        }
        if let Some(dark_surface) = params.dark_surface.as_deref() {
            self.settings.dark_surface = normalize_dark_surface(dark_surface);
            if self.settings.dark {
                self.settings.new_look = self.settings.dark_surface == "nocny2";
            }
        }
        if let Some(new_look) = params.new_look {
            self.settings.new_look = new_look;
            if params.light_surface.is_none() && params.dark_surface.is_none() {
                if new_look {
                    self.settings.light_surface = "papier2".to_string();
                    self.settings.dark_surface = "nocny2".to_string();
                } else {
                    if self.settings.light_surface == "papier2" {
                        self.settings.light_surface = "paper".to_string();
                    }
                    if self.settings.dark_surface == "nocny2" {
                        self.settings.dark_surface = "graphite".to_string();
                    }
                }
            }
        }
        if let Some(accent) = params.accent {
            self.settings.accent = accent;
        }
        if let Some(custom_accent) = params.custom_accent.as_deref() {
            let norm = brulion_app_ui::palette::normalize_color(custom_accent);
            self.settings.custom_accent = norm;
        }
        if let Some(outline_style) = params.outline_style {
            self.settings.outline_style = outline_style;
        }
        if let Some(reduce_motion) = params.reduce_motion {
            self.settings.reduce_motion = reduce_motion;
        }
        if let Some(scale) = params.interface_scale {
            self.settings.interface_scale = normalize_interface_scale(scale);
        }
        if let Some(density) = params.density {
            self.settings.density = density;
        }
        if let Some(font) = params.ui_font.as_deref() {
            self.settings.ui_font = sanitize_font_name(font);
        }
        if let Some(font) = params.reading_font.as_deref() {
            self.settings.reading_font = sanitize_font_name(font);
        }
        if let Some(font) = params.mono_font.as_deref() {
            self.settings.mono_font = sanitize_font_name(font);
        }
        self.bump_state_revision();
        self.emit_theme_changed();
        self.effective_theme_response(None)
    }

    fn reset_look(&mut self) -> crate::protocol::ThemeResponse {
        let defaults = AppSettingsSnapshot::default();
        self.settings.dark = defaults.dark;
        self.settings.theme_mode = defaults.theme_mode;
        self.settings.new_look = defaults.new_look;
        self.settings.accent = defaults.accent;
        self.settings.custom_accent = defaults.custom_accent;
        self.settings.light_surface = defaults.light_surface;
        self.settings.dark_surface = defaults.dark_surface;
        self.settings.outline_style = defaults.outline_style;
        self.settings.reduce_motion = defaults.reduce_motion;
        self.settings.interface_scale = defaults.interface_scale;
        self.settings.density = UiDensity::Comfortable;
        self.settings.ui_font = defaults.ui_font;
        self.settings.reading_font = defaults.reading_font;
        self.settings.mono_font = defaults.mono_font;
        self.active_theme_path = None;
        self.active_theme_layer = None;
        self.bump_state_revision();
        self.emit_theme_changed();
        self.effective_theme_response(None)
    }

    fn themes_apply(&mut self, params: &ThemesApplyParams) -> Result<ThemesApplyResult, RpcError> {
        let requested = params
            .theme_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let applied_tokens = if let Some(raw_path) = requested {
            let (norm, layer, count) = {
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                load_theme_page_layer(&mut open.vault, raw_path)?
            };
            self.active_theme_path = Some(norm);
            self.active_theme_layer = Some(layer);
            count
        } else {
            self.active_theme_path = None;
            self.active_theme_layer = None;
            0
        };

        let mut css_variables = compute_css_variables_full(
            self.settings.dark,
            self.settings.new_look,
            &self.settings.light_surface,
            &self.settings.dark_surface,
            self.settings.accent,
            &self.settings.custom_accent,
            self.active_theme_layer.as_ref(),
        );
        let overlay = self.current_extension_overlay(self.settings.dark);
        for (k, v) in overlay.theme_vars {
            css_variables.insert(k, v);
        }
        self.bump_state_revision();
        self.emit_theme_changed();

        Ok(ThemesApplyResult {
            active_theme_path: self.active_theme_path.clone(),
            applied_tokens,
            css_variables,
        })
    }

    /// `journal.dayPage`: where the note of a day is, or will be. Never writes: a day without a
    /// note opens as what it starts with (`page.read`), and its first change makes the file.
    fn journal_day_page(
        &mut self,
        params: &JournalDayPageParams,
    ) -> Result<JournalDayPageResult, RpcError> {
        let raw = params.date.trim();
        let day = parse_iso_date(raw)
            .ok_or_else(|| RpcError::invalid_params(format!("Not a date (YYYY-MM-DD): {raw}")))?;
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let page_id = day_note(&mut open.vault, day).to_open().to_owned();
        if page_id.is_empty() {
            return Err(RpcError::invalid_params(format!(
                "No journal page for {raw}"
            )));
        }
        let exists = open.vault.exists(&page_id) || on_disk(&open.vault, &page_id);
        Ok(JournalDayPageResult {
            date: iso_date(day),
            page_id,
            exists,
        })
    }

    fn page_read(&mut self, raw_page_id: &str) -> Result<PageDetail, RpcError> {
        let norm = normalize_page_id(raw_page_id)?;
        let ctx = self.view_context();
        if is_encrypted_note_path(&norm) {
            if let Some((decrypted, hint)) = self.resolve_unlocked_encrypted_note(&norm)? {
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let session = self
                    .sessions
                    .entry(norm.clone())
                    .or_insert_with(|| PageEditorSession::from_source(&decrypted));
                session.sync_from_source(&decrypted);
                return Ok(build_unlocked_encrypted_page_detail(
                    &mut open.vault,
                    session,
                    &norm,
                    &decrypted,
                    &hint,
                    &open.favorites,
                    &ctx,
                ));
            }
            // (A note whose time was over a moment ago keeps its session for the last saves.)
            if self.security.note_to_save(&norm).is_none() {
                self.sessions.remove(&norm);
            }
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let raw = open
                .vault
                .read_text(&norm)
                .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?;
            let hint = read_encrypted_note_hint(&raw);
            return Ok(build_locked_encrypted_page_detail(
                &mut open.vault,
                &norm,
                &hint,
                &open.favorites,
                &ctx,
            ));
        }

        // A journal day without a note reads as what it starts with (`crate::unwritten`).
        let (now, locale) = self.now_and_locale();
        self.prime_unwritten_path(&norm);
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let note = self
            .unwritten
            .read_or_start(&mut open.vault, &norm, &now, locale)
            .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?;
        let session = self
            .sessions
            .entry(norm.clone())
            .or_insert_with(|| PageEditorSession::from_source(&note.text));
        session.sync_from_source(&note.text);
        let mut detail = build_page_detail(
            &mut open.vault,
            &open.index,
            session,
            &norm,
            &note.text,
            &open.favorites,
            &ctx,
        );
        detail.unwritten = note.unwritten.then_some(true);
        Ok(detail)
    }

    /// The note's text as a write would replace it: the decrypted text of an unlocked encrypted
    /// note, the file's text, or what a journal day (week, month) without a note starts with —
    /// and whether it is only that. A file that is there and cannot be read is an error, never
    /// an empty note.
    fn page_text_for_write(&mut self, norm: &str) -> Result<(String, bool), RpcError> {
        if is_encrypted_note_path(norm) {
            return Ok((self.encrypted_text_to_change(norm)?, false));
        }
        let (now, locale) = self.now_and_locale();
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        // Strict: a file that is not UTF-8 would be written back with U+FFFD in its letters.
        let note = self
            .unwritten
            .read_utf8_or_start(&mut open.vault, norm, &now, locale)?;
        Ok((note.text, note.unwritten))
    }

    fn page_append(&mut self, params: &PageAppendParams) -> Result<PageAppendResult, RpcError> {
        let norm = normalize_page_id(&params.page_id)?;
        if params.text.trim().is_empty() {
            return Err(RpcError::invalid_params(
                "page.append requires non-empty text",
            ));
        }
        let blank_line = params.separator == PageAppendSeparator::BlankLine;
        let is_written = |vault: &mut Vault| vault.read_binary(&norm).is_some();
        if is_encrypted_note_path(&norm) || is_written(self.open_notes()?.vault) {
            // No save of what was typed in the note: a locked one takes nothing, not even in the
            // moment left for those. (Nor does a plain one come back that a sync encrypts now.)
            let mut notes = self.open_notes()?;
            let vault_path = notes.vault.root_path().to_string();
            let changed = notes.change_note(&norm, |_, text| {
                let made = crate::page_append::append_text(text, &params.text, blank_line);
                Ok((made.content.clone(), made))
            })?;
            let warning = notes.warning;
            self.emit(ShellEvent::VaultChanged {
                vault_path,
                reason: VaultChangeReason::Pages,
            });
            self.warn(warning);
            let page = self.page_read(&norm)?;
            return Ok(PageAppendResult {
                undo: PageAppendUndo {
                    page_id: norm,
                    appended: changed.made.appended,
                    replaced: changed.made.replaced,
                    delete_if_restored_to: None,
                },
                created: false,
                page,
            });
        }
        let (current, unwritten) = self.page_text_for_write(&norm)?;
        let appended = crate::page_append::append_text(&current, &params.text, blank_line);
        let page = self.page_write(&PageWriteParams {
            page_id: norm.clone(),
            content: appended.content,
            title: None,
            base_content: Some(current.clone()),
            vault_path: None,
        })?;
        Ok(PageAppendResult {
            undo: PageAppendUndo {
                page_id: page.id.clone(),
                appended: appended.appended,
                replaced: appended.replaced,
                delete_if_restored_to: unwritten.then_some(current),
            },
            created: unwritten,
            page,
        })
    }

    fn page_unappend(&mut self, undo: &PageAppendUndo) -> Result<PageUnappendResult, RpcError> {
        let norm = normalize_page_id(&undo.page_id)?;
        let (current, unwritten) = self.page_text_for_write(&norm)?;
        let restored = (!unwritten)
            .then(|| crate::page_append::remove_appended(&current, &undo.appended, &undo.replaced))
            .flatten()
            .ok_or_else(|| {
                RpcError::page_conflict(
                    norm.clone(),
                    current.clone(),
                    "The appended text was changed or removed since; nothing was undone",
                )
            })?;
        if undo
            .delete_if_restored_to
            .as_deref()
            .is_some_and(|start| crate::page_append::same_note_text(start, &restored))
        {
            let deleted = self.page_delete(&norm)?;
            return Ok(PageUnappendResult {
                page_id: deleted.page_id,
                deleted: true,
                page: None,
            });
        }
        let page = self.page_write(&PageWriteParams {
            page_id: norm,
            content: restored,
            title: None,
            base_content: Some(current),
            vault_path: None,
        })?;
        Ok(PageUnappendResult {
            page_id: page.id.clone(),
            deleted: false,
            page: Some(page),
        })
    }

    /// Refuses a write made for the notebook `wanted` while another one is open (`None`: the caller
    /// named none).
    fn require_notebook(&self, wanted: Option<&str>) -> Result<(), RpcError> {
        let Some(wanted) = wanted else {
            return Ok(());
        };
        let open = self.open.as_ref().ok_or_else(RpcError::vault_not_open)?;
        if same_root_path(open.vault.root_path(), wanted) {
            Ok(())
        } else {
            Err(RpcError::other_vault())
        }
    }

    fn page_write(&mut self, params: &PageWriteParams) -> Result<PageDetail, RpcError> {
        let mut norm = normalize_page_id(&params.page_id)?;
        let ctx = self.view_context();

        self.require_notebook(params.vault_path.as_deref())?;
        if let Some(base) = params.base_content.as_deref() {
            let (current, _) = self.page_text_for_write(&norm)?;
            if !crate::page_append::same_note_text(base, &current) {
                return Err(RpcError::page_conflict(
                    norm,
                    current,
                    "The note changed since it was read; nothing was written",
                ));
            }
        }

        if is_encrypted_note_path(&norm) {
            let exists = self
                .open
                .as_mut()
                .ok_or_else(RpcError::vault_not_open)?
                .vault
                .exists(&norm);
            if !exists {
                return Err(RpcError::not_found(format!("Page not found: {norm}")));
            }
            if params.base_content.is_none() {
                self.refuse_whole_text_when_locked(&norm)?;
                // (With a base it was read above: a save writes over what was read only.)
                self.encrypted_text_to_change(&norm)?;
            }
            let hint = self.encrypt_and_write_unlocked_note(&norm, &params.content)?;
            let mut retarget: Option<(String, String, String)> = None;
            if let Some(new_title) = params.title.as_deref().map(str::trim)
                && !new_title.is_empty()
                && new_title != note_display_title(&norm)
            {
                let reloc = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let r = rename_page(
                        &mut open.vault,
                        Some(&open.index),
                        &norm,
                        new_title,
                        false,
                        ChangeSource::User,
                        None,
                    );
                    if !r.path.is_empty() && r.path != norm {
                        reconcile_habits_after_relocation(
                            self.fs.as_ref(),
                            open,
                            &norm,
                            &r.path,
                            Some(params.content.as_str()),
                            self.settings.language,
                        );
                    }
                    r
                };
                if !reloc.path.is_empty() && reloc.path != norm {
                    let old_path = norm;
                    norm = reloc.path;
                    self.migrate_relocated_page(&old_path, &norm, &reloc.rewritten)?;
                    retarget = Some((old_path, norm.clone(), new_title.to_string()));
                }
            }
            let (vault_path, detail) = {
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let session = self
                    .sessions
                    .entry(norm.clone())
                    .or_insert_with(|| PageEditorSession::from_source(&params.content));
                session.sync_from_source(&params.content);
                let detail = if self.security.unlocked_note(&norm).is_some() {
                    build_unlocked_encrypted_page_detail(
                        &mut open.vault,
                        session,
                        &norm,
                        &params.content,
                        &hint,
                        &open.favorites,
                        &ctx,
                    )
                } else {
                    // Saved after the time was over: the note is locked.
                    build_locked_encrypted_page_detail(
                        &mut open.vault,
                        &norm,
                        &hint,
                        &open.favorites,
                        &ctx,
                    )
                };
                (open.vault.root_path().to_string(), detail)
            };
            if let Some((old_path, new_path, title)) = retarget {
                self.retarget_tabs(&old_path, &new_path, &title);
            }
            self.emit(ShellEvent::VaultChanged {
                vault_path,
                reason: VaultChangeReason::Pages,
            });
            return Ok(detail);
        }

        let (now, locale) = self.now_and_locale();
        let (vault_path, is_journal, detail, retarget) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let dialect = dialect_config(open.vault.config());
            let is_journal = journal_date_from_path(&norm, &dialect).is_some();
            // The file there is replaced whole, but never one that is not UTF-8 (the text the
            // client has is `page.read`'s lossy one, U+FFFD in place of its letters) or one that
            // cannot be read. With a `baseContent` it was read strictly above.
            if params.base_content.is_none() {
                crate::unwritten::read_utf8_for_edit(&mut open.vault, &norm)?;
            }
            // A journal day without a note is written by this, its first change.
            if !open.vault.exists(&norm)
                && self
                    .unwritten
                    .read_or_start(&mut open.vault, &norm, &now, locale)
                    .is_none()
            {
                return Err(crate::unwritten::no_note_at(&mut open.vault, &norm));
            }
            open.vault.set_history_reason("edit");
            let wrote = open
                .vault
                .write_text(&norm, &params.content, ChangeSource::User);
            open.vault.set_history_reason("");
            if !wrote {
                return Err(RpcError::io(open.vault.error_string().to_string()));
            }
            open.sync_events();

            let mut retarget: Option<(String, String, String)> = None;
            if let Some(new_title) = params.title.as_deref().map(str::trim)
                && !new_title.is_empty()
                && new_title != paths::page_title(&norm)
            {
                let fs = self.fs.as_ref();
                let habit = habit_of_page(fs, &mut open.vault, &open.index, &norm);
                let reloc = rename_page(
                    &mut open.vault,
                    Some(&open.index),
                    &norm,
                    new_title,
                    false,
                    ChangeSource::User,
                    None,
                );
                if !reloc.path.is_empty() && reloc.path != norm {
                    open.sync_notes_gone(self.fs.as_ref(), std::slice::from_ref(&norm));
                    let old_path = norm;
                    norm = reloc.path;
                    migrate_relocated_page_state(
                        open,
                        &mut self.sessions,
                        &mut self.security,
                        &self.time_zone,
                        &old_path,
                        &norm,
                        &reloc.rewritten,
                    );
                    let title = paths::page_title(&norm);
                    rename_habit_with_page(fs, open, habit, title, self.settings.language);
                    retarget = Some((old_path, norm.clone(), new_title.to_string()));
                }
            }

            let content = open
                .vault
                .read_text(&norm)
                .unwrap_or_else(|| params.content.clone());
            let session = self
                .sessions
                .entry(norm.clone())
                .or_insert_with(|| PageEditorSession::from_source(&content));
            session.sync_from_source(&content);
            let detail = build_page_detail(
                &mut open.vault,
                &open.index,
                session,
                &norm,
                &content,
                &open.favorites,
                &ctx,
            );
            (
                open.vault.root_path().to_string(),
                is_journal,
                detail,
                retarget,
            )
        };

        if let Some((old_path, new_path, title)) = retarget {
            self.retarget_tabs(&old_path, &new_path, &title);
        }
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: if is_journal {
                VaultChangeReason::Journal
            } else {
                VaultChangeReason::Pages
            },
        });
        Ok(detail)
    }

    fn page_create(&mut self, params: &PageCreateParams) -> Result<PageDetail, RpcError> {
        let ctx = self.view_context();
        let default_mode = params.mode.unwrap_or(self.settings.default_note_mode);
        let fallback_title = match self.settings.language {
            UiLanguage::Pl => "Nowa strona",
            UiLanguage::En => "Untitled",
            UiLanguage::De => "Neue Seite",
        };
        let title = params
            .title
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .unwrap_or(fallback_title);

        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let folder = resolve_create_folder(params.folder_id.as_deref(), open.vault.config());
        let created = create_page(
            &mut open.vault,
            title,
            folder.as_deref(),
            Some(default_mode.into()),
            "",
            ChangeSource::User,
        );
        if created.path.is_empty() {
            return Err(RpcError::invalid_params(format!(
                "Cannot create page '{title}': {}",
                if created.problem.detail.is_empty() {
                    created.problem.name
                } else {
                    created.problem.detail
                }
            )));
        }
        open.sync_events();
        if created.existing && is_encrypted_note_path(&created.path) {
            let mut detail = self.page_read(&created.path)?;
            detail.existing = Some(true);
            return Ok(detail);
        }
        let content = open.vault.read_text(&created.path).unwrap_or_default();
        let session = self
            .sessions
            .entry(created.path.clone())
            .or_insert_with(|| PageEditorSession::from_source(&content));
        session.sync_from_source(&content);
        let mut detail = build_page_detail(
            &mut open.vault,
            &open.index,
            session,
            &created.path,
            &content,
            &open.favorites,
            &ctx,
        );
        detail.existing = created.existing.then_some(true);
        let vault_path = open.vault.root_path().to_string();
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });
        Ok(detail)
    }

    /// `page.followLink`: the note a clicked `[[target]]` opens (docs/SYNTAX.md §2) — the one
    /// the link resolves to (vault path, path relative to `from_page_id`, base name, alias),
    /// otherwise a new empty page where an unresolved link points: in `newPagesFolder`
    /// ("Projekty/Dom" keeps its folders). A link to a day without a note opens that day and
    /// makes nothing: the day's note is written by the first change there, as any new day's
    /// (`crate::unwritten`). A missing attachment (`[[scan.pdf]]`) is never made a page.
    fn page_follow_link(
        &mut self,
        params: &PageFollowLinkParams,
    ) -> Result<PageFollowLinkResult, RpcError> {
        let target = clean_target(&params.target, TargetForm::Raw);
        if target.trim().is_empty() {
            return Err(RpcError::invalid_params("Link target cannot be empty"));
        }
        let from = match params
            .from_page_id
            .as_deref()
            .map(str::trim)
            .filter(|raw| !raw.is_empty())
        {
            Some(raw) => normalize_page_id(raw)?,
            None => String::new(),
        };
        let in_docs = self.is_in_docs_vault();
        let default_mode = self.settings.default_note_mode;
        let note_title = |index: &VaultIndex, path: &str| {
            index
                .note(path)
                .map(|n| n.title.clone())
                .unwrap_or_else(|| {
                    encrypted_note_stem(path)
                        .map(|stem| paths::basename(stem).to_owned())
                        .unwrap_or_else(|| note_display_title(path))
                })
        };

        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        if let Some(hit) = open.index.resolve_link(&target, &from) {
            if !paths::is_markdown(&hit) && !is_encrypted_note_path(&hit) {
                return Err(RpcError::not_found(format!("Not a note: {hit}")));
            }
            return Ok(PageFollowLinkResult {
                title: note_title(&open.index, &hit),
                page_id: hit.to_string(),
                created: false,
            });
        }
        if !is_page_target(&target, TargetForm::Parsed) {
            return Err(RpcError::not_found(format!(
                "Attachment not found: {target}"
            )));
        }
        if let Some(enc) = resolve_encrypted_page_link(&mut open.vault, &target, &from) {
            open.sync_events();
            return Ok(PageFollowLinkResult {
                title: note_title(&open.index, &enc),
                page_id: enc,
                created: false,
            });
        }
        let wanted = new_page_path(&open.vault, &target);
        if wanted.is_empty() {
            return Err(RpcError::invalid_params(format!(
                "Not a page name: {target}"
            )));
        }
        if open.vault.exists(&wanted) {
            return Ok(PageFollowLinkResult {
                title: note_title(&open.index, &wanted),
                page_id: wanted,
                created: false,
            });
        }
        let dialect = dialect_config(open.vault.config());
        if let Some(day) = journal_date_from_path(&wanted, &dialect) {
            // A day: where its note is (also under another name the journal folder accepts) or
            // will be. Looking at a day makes no file.
            let path = day_note(&mut open.vault, day).to_open().to_owned();
            if path.is_empty() {
                return Err(RpcError::invalid_params(format!(
                    "No journal page for {}",
                    iso_date(day)
                )));
            }
            if is_encrypted_note_path(&path) {
                open.sync_events();
            }
            return Ok(PageFollowLinkResult {
                title: note_title(&open.index, &path),
                page_id: path,
                created: false,
            });
        }
        if let Some(enc) = encrypted_page_at(&mut open.vault, &wanted) {
            open.sync_events();
            return Ok(PageFollowLinkResult {
                title: note_title(&open.index, &enc),
                page_id: enc,
                created: false,
            });
        }
        if in_docs {
            return Err(RpcError::new(
                "refused",
                "Cannot create pages in the documentation notebook",
            ));
        }
        // The path is final (folders spelled as the vault spells them): created from the root.
        let made = create_page(
            &mut open.vault,
            paths::strip_markdown_extension(&wanted),
            Some(""),
            Some(default_mode.into()),
            "",
            ChangeSource::User,
        );
        if made.path.is_empty() {
            return Err(RpcError::invalid_params(format!(
                "Cannot create page '{target}': {}",
                if made.problem.detail.is_empty() {
                    made.problem.name
                } else {
                    made.problem.detail
                }
            )));
        }
        let (path, created) = (made.path, !made.existing);
        open.sync_events();
        let title = note_title(&open.index, &path);
        let vault_path = open.vault.root_path().to_string();
        if created {
            self.emit(ShellEvent::VaultChanged {
                vault_path,
                reason: VaultChangeReason::Pages,
            });
        }
        Ok(PageFollowLinkResult {
            page_id: path,
            title,
            created,
        })
    }

    fn folder_create(
        &mut self,
        params: &FolderCreateParams,
    ) -> Result<FolderCreateResult, RpcError> {
        let name = params.name.trim();
        if name.is_empty() {
            return Err(RpcError::invalid_params("Folder name cannot be empty"));
        }
        validate_relative_folder_input(name)?;

        let ctx = self.view_context();
        let (vault_path, result) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let parent = match params.parent_folder_id.as_deref() {
                Some(raw_parent) => resolve_folder_path(raw_parent, open.vault.config())?,
                None => String::new(),
            };
            let raw_path = if parent.is_empty() {
                name.to_string()
            } else {
                format!("{parent}/{name}")
            };
            let created = create_folder(&mut open.vault, &raw_path);
            if created.path.is_empty() || !created.problem.is_ok() {
                let reason = if !created.problem.detail.is_empty() {
                    created.problem.detail
                } else if !created.problem.name.is_empty() {
                    created.problem.name
                } else {
                    format!("{:?}", created.problem.kind)
                };
                return match created.problem.kind {
                    PathProblemKind::Failed => Err(RpcError::io(format!(
                        "Cannot create folder '{raw_path}': {reason}"
                    ))),
                    _ => Err(RpcError::invalid_params(format!(
                        "Cannot create folder '{raw_path}': {reason}"
                    ))),
                };
            }
            open.sync_events();
            let dummy = format!("{}/_.md", created.path);
            let (folder_id, folder_name, _) =
                folder_meta_for_path(&dummy, open.vault.config(), ctx.language);
            let vault_path = open.vault.root_path().to_string();
            (
                vault_path,
                FolderCreateResult {
                    folder_id,
                    folder_name,
                    path: created.path,
                },
            )
        };
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });
        Ok(result)
    }

    fn folder_rename(
        &mut self,
        params: &FolderRenameParams,
    ) -> Result<FolderRelocateResult, RpcError> {
        let new_name = params.name.trim();
        if new_name.is_empty() {
            return Err(RpcError::invalid_params("Folder name cannot be empty"));
        }
        if new_name.contains('/') || new_name.contains('\\') {
            return Err(RpcError::invalid_params(
                "Folder name cannot contain path separators; use folder.move to relocate",
            ));
        }
        if new_name == "." || new_name == ".." || new_name.starts_with('.') {
            return Err(RpcError::invalid_params(
                "Folder name cannot start with '.' or be '.' / '..'",
            ));
        }
        if is_protected_folder_path(new_name) {
            return Err(RpcError::invalid_params(format!(
                "Cannot rename folder to protected name '{new_name}'"
            )));
        }

        let fs = Arc::clone(&self.fs);
        let (spelled_from, moved_files, reloc) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let spelled_from =
                validate_mutable_folder_source(fs.as_ref(), open, &params.folder_id)?;
            let prefix = format!("{spelled_from}/");
            let moved_files: Vec<String> = open
                .vault
                .files()
                .into_iter()
                .filter(|f| f.path.starts_with(&prefix))
                .map(|f| f.path)
                .collect();
            let reloc = rename_folder(
                &mut open.vault,
                Some(&open.index),
                &spelled_from,
                new_name,
                false,
                ChangeSource::User,
                None,
            );
            (spelled_from, moved_files, reloc)
        };
        self.finish_folder_relocation(&spelled_from, moved_files, reloc, "rename")
    }

    fn folder_move(&mut self, params: &FolderMoveParams) -> Result<FolderRelocateResult, RpcError> {
        let fs = Arc::clone(&self.fs);
        let (spelled_from, moved_files, reloc) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let spelled_from =
                validate_mutable_folder_source(fs.as_ref(), open, &params.folder_id)?;
            let raw_target = resolve_folder_path(&params.target_folder_id, open.vault.config())?;
            let target = if raw_target.is_empty() {
                String::new()
            } else {
                if is_protected_folder_path(&raw_target) {
                    return Err(RpcError::invalid_params(format!(
                        "Cannot move folder into protected directory '{raw_target}'"
                    )));
                }
                let root = open.vault.root_path().to_string();
                validate_no_symlink_components(fs.as_ref(), &root, &raw_target)?;
                let spelled_target = open.vault.existing_case(&raw_target);
                if is_protected_folder_path(&spelled_target) {
                    return Err(RpcError::invalid_params(format!(
                        "Cannot move folder into protected directory '{spelled_target}'"
                    )));
                }
                validate_no_symlink_components(fs.as_ref(), &root, &spelled_target)?;
                if let Some(st) = open.vault.stat(&spelled_target)
                    && !st.is_dir
                {
                    return Err(RpcError::invalid_params(format!(
                        "Target path is not a folder: '{spelled_target}'"
                    )));
                }
                let from_lower = spelled_from.to_lowercase();
                let target_lower = spelled_target.to_lowercase();
                if target_lower == from_lower || target_lower.starts_with(&format!("{from_lower}/"))
                {
                    return Err(RpcError::invalid_params(
                        "Cannot move a folder into itself or one of its subfolders",
                    ));
                }
                spelled_target
            };
            let prefix = format!("{spelled_from}/");
            let moved_files: Vec<String> = open
                .vault
                .files()
                .into_iter()
                .filter(|f| f.path.starts_with(&prefix))
                .map(|f| f.path)
                .collect();
            let reloc = move_path(
                &mut open.vault,
                Some(&open.index),
                &spelled_from,
                &target,
                ChangeSource::User,
                None,
            );
            (spelled_from, moved_files, reloc)
        };
        self.finish_folder_relocation(&spelled_from, moved_files, reloc, "move")
    }

    fn finish_folder_relocation(
        &mut self,
        old_path: &str,
        moved_files: Vec<String>,
        reloc: Relocation,
        verb: &str,
    ) -> Result<FolderRelocateResult, RpcError> {
        if reloc.path.is_empty() || !reloc.problem.is_ok() {
            return match reloc.problem.kind {
                PathProblemKind::Missing => {
                    Err(RpcError::not_found(format!("Folder not found: {old_path}")))
                }
                PathProblemKind::Failed => {
                    let detail = if !reloc.problem.detail.is_empty() {
                        reloc.problem.detail
                    } else {
                        "filesystem operation failed".to_string()
                    };
                    Err(RpcError::io(format!(
                        "Cannot {verb} folder '{old_path}': {detail}"
                    )))
                }
                _ => {
                    let detail = if !reloc.problem.detail.is_empty() {
                        reloc.problem.detail
                    } else if !reloc.problem.name.is_empty() {
                        reloc.problem.name
                    } else {
                        format!("{:?}", reloc.problem.kind)
                    };
                    Err(RpcError::invalid_params(format!(
                        "Cannot {verb} folder '{old_path}': {detail}"
                    )))
                }
            };
        }

        let ctx = self.view_context();
        let new_path = reloc.path;
        let old_prefix = format!("{old_path}/");
        let pairs: Vec<(String, String)> = moved_files
            .into_iter()
            .filter_map(|old_file| {
                let tail = old_file.strip_prefix(&old_prefix)?;
                Some((old_file.clone(), format!("{new_path}/{tail}")))
            })
            .collect();

        let (vault_path, folder_id, folder_name) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            open.sync_events();
            for (old_file, new_file) in &pairs {
                migrate_relocated_page_state(
                    open,
                    &mut self.sessions,
                    &mut self.security,
                    &self.time_zone,
                    old_file,
                    new_file,
                    &[],
                );
            }
            for rewritten_path in &reloc.rewritten {
                if let Some(session) = self.sessions.get_mut(rewritten_path)
                    && let Some(updated_text) = open.vault.read_text(rewritten_path)
                {
                    session.sync_from_source(&updated_text);
                }
            }
            let dummy = format!("{new_path}/_.md");
            let (folder_id, folder_name, _) =
                folder_meta_for_path(&dummy, open.vault.config(), ctx.language);
            (open.vault.root_path().to_string(), folder_id, folder_name)
        };

        self.retarget_folder_tabs(old_path, &new_path);
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });
        Ok(FolderRelocateResult {
            old_path: old_path.to_string(),
            path: new_path,
            folder_id,
            folder_name,
            rewritten: reloc.rewritten,
            not_utf8: reloc.not_utf8,
        })
    }

    fn folder_delete(
        &mut self,
        params: &FolderDeleteParams,
    ) -> Result<FolderDeleteResult, RpcError> {
        let fs = Arc::clone(&self.fs);
        let (spelled_from, removed_files, deleted) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let spelled_from =
                validate_mutable_folder_source(fs.as_ref(), open, &params.folder_id)?;
            let prefix = format!("{spelled_from}/");
            let removed_files: Vec<String> = open
                .vault
                .files()
                .into_iter()
                .filter(|f| f.path.starts_with(&prefix))
                .map(|f| f.path)
                .collect();
            let deleted = delete_path(&mut open.vault, &spelled_from, ChangeSource::User);
            (spelled_from, removed_files, deleted)
        };
        if deleted.trash_path.is_empty() {
            if deleted.problem.kind == PathProblemKind::Missing {
                return Ok(FolderDeleteResult {
                    deleted: false,
                    path: spelled_from,
                    trash_path: String::new(),
                });
            }
            return Err(RpcError::io(format!(
                "Cannot delete folder '{spelled_from}': {}",
                deleted.problem.detail
            )));
        }

        let vault_path = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            open.sync_notes_gone(self.fs.as_ref(), &removed_files);
            for path in &removed_files {
                if open.favorites.remove(path) {
                    save_favorite(&mut open.vault, path, false);
                }
                self.sessions.remove(path);
                self.security.lock_page(path);
            }
            open.vault.root_path().to_string()
        };

        let prefix = format!("{spelled_from}/");
        let active_removed_pos = self
            .tabs
            .iter()
            .position(|tab| tab.id == self.active_tab_id && tab_references_prefix(tab, &prefix));
        self.tabs.retain(|tab| !tab_references_prefix(tab, &prefix));
        if let Some(pos) = active_removed_pos
            && !self.tabs.is_empty()
        {
            let next_idx = pos.saturating_sub(1).min(self.tabs.len() - 1);
            self.active_tab_id = self.tabs[next_idx].id.clone();
        }
        self.ensure_valid_tabs();
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });
        Ok(FolderDeleteResult {
            deleted: true,
            path: spelled_from,
            trash_path: deleted.trash_path,
        })
    }

    fn page_rename(&mut self, params: &PageRenameParams) -> Result<PageDetail, RpcError> {
        let old_path = normalize_page_id(&params.page_id)?;
        let new_title = params.title.trim();
        if new_title.is_empty() {
            return Err(RpcError::invalid_params("New page title cannot be empty"));
        }
        let enc_plaintext = (is_encrypted_note_path(&old_path)
            && self.security.unlocked_note(&old_path).is_some())
        .then(|| self.encrypted_text_to_change(&old_path).ok())
        .flatten();
        let fs = Arc::clone(&self.fs);
        let (habit, reloc) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let habit = habit_of_page(fs.as_ref(), &mut open.vault, &open.index, &old_path);
            let reloc = rename_page(
                &mut open.vault,
                Some(&open.index),
                &old_path,
                new_title,
                false,
                ChangeSource::User,
                None,
            );
            (habit, reloc)
        };
        let detail =
            self.finish_page_relocation(&old_path, reloc, "rename", enc_plaintext.as_deref())?;
        if let Some(open) = &mut self.open {
            let language = self.settings.language;
            rename_habit_with_page(fs.as_ref(), open, habit, &detail.title, language);
        }
        Ok(detail)
    }

    fn page_move(&mut self, params: &PageMoveParams) -> Result<PageDetail, RpcError> {
        let old_path = normalize_page_id(&params.page_id)?;
        let enc_plaintext = (is_encrypted_note_path(&old_path)
            && self.security.unlocked_note(&old_path).is_some())
        .then(|| self.encrypted_text_to_change(&old_path).ok())
        .flatten();
        let reloc = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let target_folder = resolve_folder_path(&params.folder_id, open.vault.config())?;
            move_path(
                &mut open.vault,
                Some(&open.index),
                &old_path,
                &target_folder,
                ChangeSource::User,
                None,
            )
        };
        self.finish_page_relocation(&old_path, reloc, "move", enc_plaintext.as_deref())
    }

    /// Moves a relocated note's state (favourite, editor session, comments, security cache)
    /// from `old_path` to `new_path`; see [`migrate_relocated_page_state`].
    fn migrate_relocated_page(
        &mut self,
        old_path: &str,
        new_path: &str,
        rewritten: &[String],
    ) -> Result<(), RpcError> {
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        migrate_relocated_page_state(
            open,
            &mut self.sessions,
            &mut self.security,
            &self.time_zone,
            old_path,
            new_path,
            rewritten,
        );
        Ok(())
    }

    fn finish_page_relocation(
        &mut self,
        old_path: &str,
        reloc: Relocation,
        verb: &str,
        enc_plaintext: Option<&str>,
    ) -> Result<PageDetail, RpcError> {
        let ctx = self.view_context();
        if reloc.path.is_empty() || !reloc.problem.is_ok() {
            return match reloc.problem.kind {
                PathProblemKind::Missing => {
                    Err(RpcError::not_found(format!("Page not found: {old_path}")))
                }
                _ => {
                    let detail = if !reloc.problem.detail.is_empty() {
                        reloc.problem.detail
                    } else if !reloc.problem.name.is_empty() {
                        reloc.problem.name
                    } else {
                        format!("{:?}", reloc.problem.kind)
                    };
                    Err(RpcError::invalid_params(format!(
                        "Cannot {verb} page '{old_path}': {detail}"
                    )))
                }
            };
        }

        let (vault_path, new_path) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let new_path = reloc.path;
            reconcile_habits_after_relocation(
                self.fs.as_ref(),
                open,
                old_path,
                &new_path,
                enc_plaintext,
                self.settings.language,
            );
            migrate_relocated_page_state(
                open,
                &mut self.sessions,
                &mut self.security,
                &self.time_zone,
                old_path,
                &new_path,
                &reloc.rewritten,
            );
            (open.vault.root_path().to_string(), new_path)
        };

        if is_encrypted_note_path(&new_path) {
            let detail = self.page_read(&new_path)?;
            let resolved_title = detail.title.clone();
            self.retarget_tabs(old_path, &new_path, &resolved_title);
            self.emit(ShellEvent::VaultChanged {
                vault_path,
                reason: VaultChangeReason::Pages,
            });
            return Ok(detail);
        }

        let detail = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let content = open.vault.read_text(&new_path).unwrap_or_default();
            let session = self
                .sessions
                .entry(new_path.clone())
                .or_insert_with(|| PageEditorSession::from_source(&content));
            session.sync_from_source(&content);
            build_page_detail(
                &mut open.vault,
                &open.index,
                session,
                &new_path,
                &content,
                &open.favorites,
                &ctx,
            )
        };
        let resolved_title = detail.title.clone();
        self.retarget_tabs(old_path, &new_path, &resolved_title);
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });
        Ok(detail)
    }

    fn page_delete(&mut self, raw_page_id: &str) -> Result<PageDeleteResult, RpcError> {
        let page = self.trash_page(raw_page_id)?;
        if page.deleted {
            self.follow_deleted_pages(std::slice::from_ref(&page.page_id))?;
        }
        Ok(page)
    }

    /// Moves a page to the trash; [`Self::follow_deleted_pages`] is to be called next, once for
    /// all the pages deleted together.
    fn trash_page(&mut self, raw_page_id: &str) -> Result<PageDeleteResult, RpcError> {
        let norm = normalize_page_id(raw_page_id)?;
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let deleted = delete_path(&mut open.vault, &norm, ChangeSource::User);
        if deleted.trash_path.is_empty() {
            if deleted.problem.kind == PathProblemKind::Missing {
                return Ok(PageDeleteResult {
                    deleted: false,
                    page_id: norm,
                });
            }
            return Err(RpcError::io(deleted.problem.detail));
        }
        Ok(PageDeleteResult {
            deleted: true,
            page_id: norm,
        })
    }

    /// The index, the habits, the favourites and the tabs after pages went to the trash.
    fn follow_deleted_pages(&mut self, paths: &[String]) -> Result<(), RpcError> {
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        open.sync_notes_gone(self.fs.as_ref(), paths);
        for path in paths {
            self.forget_deleted_page(path)?;
        }
        Ok(())
    }

    fn forget_deleted_page(&mut self, path: &str) -> Result<(), RpcError> {
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        if open.favorites.remove(path) {
            save_favorite(&mut open.vault, path, false);
        }
        self.sessions.remove(path);
        self.security.lock_page(path);
        let vault_path = open.vault.root_path().to_string();

        let active_removed_pos = self.tabs.iter().position(|tab| {
            tab.id == self.active_tab_id
                && tab.target.destination == DestinationKind::Page
                && tab.target.page_id.as_deref() == Some(path)
        });
        self.tabs.retain(|tab| {
            !(tab.target.destination == DestinationKind::Page
                && tab.target.page_id.as_deref() == Some(path))
        });
        if let Some(pos) = active_removed_pos
            && !self.tabs.is_empty()
        {
            let next_idx = pos.saturating_sub(1).min(self.tabs.len() - 1);
            self.active_tab_id = self.tabs[next_idx].id.clone();
        }
        self.ensure_valid_tabs();
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });
        Ok(())
    }

    fn page_backlinks(
        &mut self,
        raw_page_id: &str,
    ) -> Result<crate::protocol::PageBacklinksResult, RpcError> {
        let norm = normalize_page_id(raw_page_id)?;
        let ctx = self.view_context();
        let (now, locale) = self.now_and_locale();
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        // A journal day without a note has its links too: what already names it.
        if !open.vault.exists(&norm)
            && self
                .unwritten
                .start_text(&mut open.vault, &norm, &now, locale)
                .is_none()
        {
            return Err(RpcError::not_found(format!("Page not found: {norm}")));
        }
        Ok(build_backlinks(
            &mut open.vault,
            &open.index,
            &mut self.sessions,
            &norm,
            &ctx,
        ))
    }

    fn page_outline(&mut self, raw_page_id: &str) -> Result<PageOutlineResult, RpcError> {
        let norm = normalize_page_id(raw_page_id)?;
        if is_encrypted_note_path(&norm) {
            let Some((decrypted, _)) = self.resolve_unlocked_encrypted_note(&norm)? else {
                return Ok(PageOutlineResult { items: Vec::new() });
            };
            let session = self
                .sessions
                .entry(norm)
                .or_insert_with(|| PageEditorSession::from_source(&decrypted));
            session.sync_from_source(&decrypted);
            return Ok(PageOutlineResult {
                items: session.outline_headings(),
            });
        }
        let (now, locale) = self.now_and_locale();
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let content = self
            .unwritten
            .read_or_start(&mut open.vault, &norm, &now, locale)
            .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?
            .text;
        let session = self
            .sessions
            .entry(norm)
            .or_insert_with(|| PageEditorSession::from_source(&content));
        session.sync_from_source(&content);
        Ok(PageOutlineResult {
            items: session.outline_headings(),
        })
    }

    fn page_rich_blocks(&mut self, raw_page_id: &str) -> Result<PageRichBlocksResult, RpcError> {
        let norm = normalize_page_id(raw_page_id)?;
        let ctx = RichBlocksContext {
            now: self.clock.now_local(),
            tz: self.time_zone.clone(),
            language: self.settings.language,
            dark: self.settings.dark,
            new_look: self.settings.new_look,
            accent: self.settings.accent,
        };
        if is_encrypted_note_path(&norm) {
            let Some((decrypted, _)) = self.resolve_unlocked_encrypted_note(&norm)? else {
                return Ok(PageRichBlocksResult {
                    page_id: norm,
                    ..PageRichBlocksResult::default()
                });
            };
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            return Ok(compute_page_rich_blocks(
                &mut open.vault,
                &open.index,
                &norm,
                &decrypted,
                &ctx,
            ));
        }
        let (now, locale) = self.now_and_locale();
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let content = self
            .unwritten
            .read_or_start(&mut open.vault, &norm, &now, locale)
            .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?
            .text;
        Ok(compute_page_rich_blocks(
            &mut open.vault,
            &open.index,
            &norm,
            &content,
            &ctx,
        ))
    }

    fn page_toggle_favorite(
        &mut self,
        raw_page_id: &str,
    ) -> Result<PageToggleFavoriteResult, RpcError> {
        let norm = normalize_page_id(raw_page_id)?;
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        if !open.vault.exists(&norm) {
            return Err(RpcError::not_found(format!("Page not found: {norm}")));
        }
        let favorite = if open.favorites.remove(&norm) {
            false
        } else {
            open.favorites.insert(norm.clone());
            true
        };
        save_favorite(&mut open.vault, &norm, favorite);
        let vault_path = open.vault.root_path().to_string();
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });
        Ok(PageToggleFavoriteResult {
            page_id: norm,
            favorite,
        })
    }

    fn page_set_property(
        &mut self,
        params: &PageSetPropertyParams,
    ) -> Result<PagePropertiesResult, RpcError> {
        let norm = normalize_page_id(&params.page_id)?;
        if is_encrypted_note_path(&norm) {
            let content = self.encrypted_text_to_change(&norm)?;
            check_set_property(&norm, &content, params)?;
            let (updated, properties) = set_property_in_content(
                &content,
                &params.key,
                &params.value,
                params.value_type.as_deref(),
            )?;
            if updated != content {
                let _ = self.encrypt_and_write_unlocked_note(&norm, &updated)?;
                if let Some(session) = self.sessions.get_mut(&norm) {
                    session.sync_from_source(&updated);
                }
                let vault_path = self.require_vault()?.vault.root_path().to_string();
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
            }
            return Ok(self.encrypted_note_properties(&norm, properties));
        }

        // A journal day without a note: the property is its first change.
        let (now, locale) = self.now_and_locale();
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let content = self
            .unwritten
            .read_utf8_or_start(&mut open.vault, &norm, &now, locale)?
            .text;
        check_set_property(&norm, &content, params)?;
        let (updated, properties) = set_property_in_content(
            &content,
            &params.key,
            &params.value,
            params.value_type.as_deref(),
        )?;
        if updated != content {
            if !open.vault.write_text(&norm, &updated, ChangeSource::User) {
                return Err(RpcError::io(open.vault.error_string().to_string()));
            }
            open.sync_events();
            if let Some(session) = self.sessions.get_mut(&norm) {
                session.sync_from_source(&updated);
            }
            let vault_path = open.vault.root_path().to_string();
            self.emit(ShellEvent::VaultChanged {
                vault_path,
                reason: VaultChangeReason::Pages,
            });
        }
        Ok(PagePropertiesResult {
            properties,
            locked: false,
        })
    }

    fn page_delete_property(
        &mut self,
        params: &PageDeletePropertyParams,
    ) -> Result<PagePropertiesResult, RpcError> {
        let norm = normalize_page_id(&params.page_id)?;
        if is_encrypted_note_path(&norm) {
            let content = self.encrypted_text_to_change(&norm)?;
            check_property_base(
                &norm,
                &content,
                &params.key,
                params.base_value.as_deref(),
                None,
            )?;
            let (updated, properties) = delete_property_in_content(&content, &params.key)?;
            if updated != content {
                let _ = self.encrypt_and_write_unlocked_note(&norm, &updated)?;
                if let Some(session) = self.sessions.get_mut(&norm) {
                    session.sync_from_source(&updated);
                }
                let vault_path = self.require_vault()?.vault.root_path().to_string();
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
            }
            return Ok(self.encrypted_note_properties(&norm, properties));
        }

        // A journal day without a note: the property is its first change.
        let (now, locale) = self.now_and_locale();
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let content = self
            .unwritten
            .read_utf8_or_start(&mut open.vault, &norm, &now, locale)?
            .text;
        check_property_base(
            &norm,
            &content,
            &params.key,
            params.base_value.as_deref(),
            None,
        )?;
        let (updated, properties) = delete_property_in_content(&content, &params.key)?;
        if updated != content {
            if !open.vault.write_text(&norm, &updated, ChangeSource::User) {
                return Err(RpcError::io(open.vault.error_string().to_string()));
            }
            open.sync_events();
            if let Some(session) = self.sessions.get_mut(&norm) {
                session.sync_from_source(&updated);
            }
            let vault_path = open.vault.root_path().to_string();
            self.emit(ShellEvent::VaultChanged {
                vault_path,
                reason: VaultChangeReason::Pages,
            });
        }
        Ok(PagePropertiesResult {
            properties,
            locked: false,
        })
    }

    fn editor_open(&mut self, params: &EditorOpenParams) -> Result<EditorStateResult, RpcError> {
        let norm = normalize_page_id(&params.page_id)?;
        let today = self.clock.now_local().date();
        let language = self.settings.language;

        if is_encrypted_note_path(&norm) {
            let Some((mut content, _)) = self.resolve_unlocked_encrypted_note(&norm)? else {
                return Ok(EditorStateResult {
                    page_id: norm,
                    mode: NoteMode::Document,
                    blocks: Vec::new(),
                    source: String::new(),
                    draft_kept_as: None,
                    focus: None,
                    locked: true,
                    changes: Vec::new(),
                });
            };
            let dialect = dialect_config(self.require_vault()?.vault.config());
            let current_mode: NoteMode = resolve_note_mode(&content, false, &dialect).mode.into();
            let mut effective_mode = current_mode;
            if let Some(target_mode) = params.mode
                && target_mode != current_mode
            {
                let updated = set_note_mode_key(&content, Some(target_mode.into()));
                if updated != content {
                    let _ = self.encrypt_and_write_unlocked_note(&norm, &updated)?;
                    content = updated;
                }
                effective_mode = target_mode;
            }
            let session = self
                .sessions
                .entry(norm.clone())
                .or_insert_with(|| PageEditorSession::from_source(&content));
            session.sync_from_source(&content);
            let blocks = session.to_editor_blocks(None, today, language);
            return Ok(EditorStateResult {
                page_id: norm,
                mode: effective_mode,
                blocks,
                source: content,
                draft_kept_as: None,
                focus: None,
                locked: false,
                changes: Vec::new(),
            });
        }

        let (now, locale) = self.now_and_locale();
        self.prime_unwritten_path(&norm);
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let dialect = dialect_config(open.vault.config());
        let is_journal = journal_date_from_path(&norm, &dialect).is_some();

        // A journal day without a note opens as what it starts with (`crate::unwritten`).
        let mut content = self
            .unwritten
            .read_or_start(&mut open.vault, &norm, &now, locale)
            .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?
            .text;

        let current_mode: NoteMode = resolve_note_mode(&content, is_journal, &dialect)
            .mode
            .into();
        let mut effective_mode = current_mode;
        if let Some(target_mode) = params.mode
            && target_mode != current_mode
        {
            let mut updated = set_note_mode_key(&content, Some(target_mode.into()));
            if updated != content {
                // The switch writes the note: read it again strictly, as `content` is decoded
                // lossily (for looking only) and a file that is not UTF-8 must not be written.
                let strict = self
                    .unwritten
                    .read_utf8_or_start(&mut open.vault, &norm, &now, locale)?
                    .text;
                updated = set_note_mode_key(&strict, Some(target_mode.into()));
                if !open.vault.write_text(&norm, &updated, ChangeSource::User) {
                    return Err(RpcError::io(open.vault.error_string().to_string()));
                }
                open.sync_events();
                content = updated;
            }
            effective_mode = target_mode;
        }

        let session = self
            .sessions
            .entry(norm.clone())
            .or_insert_with(|| PageEditorSession::from_source(&content));
        session.sync_from_source(&content);
        let blocks = session.to_editor_blocks(open.index.note(&norm), today, language);

        Ok(EditorStateResult {
            page_id: norm,
            mode: effective_mode,
            blocks,
            source: content,
            draft_kept_as: None,
            focus: None,
            locked: false,
            changes: Vec::new(),
        })
    }

    fn editor_blocks(&mut self, raw_page_id: &str) -> Result<EditorStateResult, RpcError> {
        let norm = normalize_page_id(raw_page_id)?;
        let today = self.clock.now_local().date();
        let language = self.settings.language;

        if is_encrypted_note_path(&norm) {
            let Some((content, _)) = self.resolve_unlocked_encrypted_note(&norm)? else {
                return Ok(EditorStateResult {
                    page_id: norm,
                    mode: NoteMode::Document,
                    blocks: Vec::new(),
                    source: String::new(),
                    draft_kept_as: None,
                    focus: None,
                    locked: true,
                    changes: Vec::new(),
                });
            };
            let dialect = dialect_config(self.require_vault()?.vault.config());
            let mode: NoteMode = resolve_note_mode(&content, false, &dialect).mode.into();
            let session = self
                .sessions
                .entry(norm.clone())
                .or_insert_with(|| PageEditorSession::from_source(&content));
            session.sync_from_source(&content);
            let blocks = session.to_editor_blocks(None, today, language);
            return Ok(EditorStateResult {
                page_id: norm,
                mode,
                blocks,
                source: content,
                draft_kept_as: None,
                focus: None,
                locked: false,
                changes: Vec::new(),
            });
        }

        let (now, locale) = self.now_and_locale();
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let content = self
            .unwritten
            .read_or_start(&mut open.vault, &norm, &now, locale)
            .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?
            .text;
        let dialect = dialect_config(open.vault.config());
        let is_journal = journal_date_from_path(&norm, &dialect).is_some();
        let mode: NoteMode = resolve_note_mode(&content, is_journal, &dialect)
            .mode
            .into();
        let session = self
            .sessions
            .entry(norm.clone())
            .or_insert_with(|| PageEditorSession::from_source(&content));
        session.sync_from_source(&content);
        let blocks = session.to_editor_blocks(open.index.note(&norm), today, language);

        Ok(EditorStateResult {
            page_id: norm,
            mode,
            blocks,
            source: content,
            draft_kept_as: None,
            focus: None,
            locked: false,
            changes: Vec::new(),
        })
    }

    fn editor_command(
        &mut self,
        params: &EditorCommandParams,
    ) -> Result<EditorStateResult, RpcError> {
        let norm = normalize_page_id(&params.page_id)?;
        let today = self.clock.now_local().date();
        let language = self.settings.language;

        if is_encrypted_note_path(&norm) {
            let replaces_all = matches!(params.command, EditorCommand::ReplaceSource { .. });
            let dialect = dialect_config(self.require_vault()?.vault.config());
            let mut attempts = 0;
            // The session as it was before the last attempt.
            let mut before;
            let outcome = loop {
                attempts += 1;
                let existing = self.encrypted_text_to_change(&norm)?;
                if replaces_all {
                    self.refuse_whole_text_when_locked(&norm)?;
                }
                let current_mode: NoteMode =
                    resolve_note_mode(&existing, false, &dialect).mode.into();
                let session = self
                    .sessions
                    .entry(norm.clone())
                    .or_insert_with(|| PageEditorSession::from_source(&existing));
                session.sync_from_source(&existing);
                before = session.clone();
                let outcome = session.apply_command(&params.command, current_mode, today)?;
                if !outcome.source_changed {
                    break outcome;
                }
                let Err(err) = self.encrypt_and_write_unlocked_note(&norm, &outcome.source) else {
                    let vault_path = self.require_vault()?.vault.root_path().to_string();
                    self.emit(ShellEvent::VaultChanged {
                        vault_path,
                        reason: VaultChangeReason::Pages,
                    });
                    break outcome;
                };
                // (As below. A note that got locked meanwhile has no session any more.)
                if let Some(session) = self.sessions.get_mut(&norm) {
                    *session = before;
                }
                // A sync wrote the note between the read and the write: the command is for the
                // note as it is now, unless it brings a whole text made of the old one.
                if err.conflict.is_none() || replaces_all || attempts >= WRITE_ATTEMPTS {
                    return Err(err);
                }
            };
            let new_mode: NoteMode = resolve_note_mode(&outcome.source, false, &dialect)
                .mode
                .into();
            // (Saved after the time was over: the note is locked, and no answer holds its text.)
            let locked = self.security.unlocked_note(&norm).is_none();
            let (blocks, source, changes) = if locked {
                Default::default()
            } else {
                let session = self.sessions.get(&norm);
                let blocks = session.map(|s| s.to_editor_blocks(None, today, language));
                let changes = session.map(|s| s.changes_since(&before));
                (
                    blocks.unwrap_or_default(),
                    outcome.source,
                    changes.unwrap_or_default(),
                )
            };
            return Ok(EditorStateResult {
                page_id: norm,
                mode: new_mode,
                blocks,
                draft_kept_as: outcome.draft_kept_as,
                focus: outcome.focus,
                source,
                locked,
                changes,
            });
        }

        let (now, locale) = self.now_and_locale();
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let dialect = dialect_config(open.vault.config());
        let is_journal = journal_date_from_path(&norm, &dialect).is_some();

        // A journal day without a note is edited from what it starts with, and the first
        // change writes its file (`crate::unwritten`). Strict: a file that is not UTF-8 or cannot
        // be read is refused, never written back with U+FFFD in its letters or taken for empty.
        let existing = self
            .unwritten
            .read_utf8_or_start(&mut open.vault, &norm, &now, locale)?
            .text;

        let current_mode: NoteMode = resolve_note_mode(&existing, is_journal, &dialect)
            .mode
            .into();
        let session = self
            .sessions
            .entry(norm.clone())
            .or_insert_with(|| PageEditorSession::from_source(&existing));
        session.sync_from_source(&existing);

        // A change that cannot be written is none: the blocks keep their ids, and the undo its steps.
        let before = session.clone();
        let outcome = session.apply_command(&params.command, current_mode, today)?;
        if outcome.source_changed {
            open.vault.set_history_reason("edit");
            let wrote = open
                .vault
                .write_text(&norm, &outcome.source, ChangeSource::User);
            open.vault.set_history_reason("");
            if !wrote {
                *session = before;
                return Err(RpcError::io(open.vault.error_string().to_string()));
            }
            open.sync_events();
        }

        let new_mode: NoteMode = resolve_note_mode(&outcome.source, is_journal, &dialect)
            .mode
            .into();
        let blocks = session.to_editor_blocks(open.index.note(&norm), today, language);
        let changes = session.changes_since(&before);
        let vault_path = open.vault.root_path().to_string();

        if outcome.source_changed {
            self.emit(ShellEvent::VaultChanged {
                vault_path,
                reason: if is_journal {
                    VaultChangeReason::Journal
                } else {
                    VaultChangeReason::Pages
                },
            });
        }

        Ok(EditorStateResult {
            page_id: norm,
            mode: new_mode,
            blocks,
            draft_kept_as: outcome.draft_kept_as,
            focus: outcome.focus,
            source: outcome.source,
            locked: false,
            changes,
        })
    }

    fn run_command(&mut self, params: &CommandsRunParams) -> Result<CommandRunResult, RpcError> {
        let id = params.command_id.trim();
        if let Some(ext_id) = required_extension_for_command(id, self.platform) {
            let vault_root = self.open.as_ref().map(|o| o.vault.root_path());
            if !is_extension_enabled_for_vault(&self.extension_enabled, vault_root, ext_id, None) {
                return Err(extension_disabled_error(ext_id, self.settings.language));
            }
        }
        self.recent_command_ids.retain(|existing| existing != id);
        self.recent_command_ids.insert(0, id.to_string());
        self.recent_command_ids.truncate(8);

        let nav_dest = match id {
            "go-journal" => Some(DestinationKind::Journal),
            "go-tasks" => Some(DestinationKind::Tasks),
            "go-calendar" => Some(DestinationKind::Calendar),
            "go-flashcards" => Some(DestinationKind::Flashcards),
            "go-habits" => Some(DestinationKind::Habits),
            "go-gym" => Some(DestinationKind::Gym),
            "go-canvas" => Some(DestinationKind::Canvas),
            "go-bases" => Some(DestinationKind::Bases),
            "go-web-viewer" => Some(DestinationKind::WebViewer),
            "go-all-pages" => Some(DestinationKind::AllPages),
            "go-tags" => Some(DestinationKind::Tags),
            "go-graph" => Some(DestinationKind::Graph),
            "go-search" => Some(DestinationKind::Search),
            "go-attachments" => Some(DestinationKind::Attachments),
            "go-agents" => Some(DestinationKind::Agents),
            "go-projects" => Some(DestinationKind::Projects),
            "go-extensions" => Some(DestinationKind::Extensions),
            "go-settings" => Some(DestinationKind::Settings),
            _ => None,
        };
        if let Some(dest) = nav_dest {
            let target = NavigateTarget::destination(dest);
            self.emit(ShellEvent::Navigate {
                target: target.clone(),
            });
            return Ok(CommandRunResult {
                ok: true,
                message: None,
                navigate: Some(target),
            });
        }

        match id {
            "new-page" => {
                let created = self.page_create(&PageCreateParams {
                    title: params.argument.clone(),
                    folder_id: None,
                    mode: None,
                })?;
                let target = NavigateTarget::page(created.id);
                self.emit(ShellEvent::Navigate {
                    target: target.clone(),
                });
                Ok(CommandRunResult {
                    ok: true,
                    message: None,
                    navigate: Some(target),
                })
            }
            "new-folder" => {
                if let Some(name) = params
                    .argument
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    let created = self.folder_create(&FolderCreateParams {
                        name: name.to_string(),
                        parent_folder_id: None,
                    })?;
                    Ok(CommandRunResult {
                        ok: true,
                        message: Some(created.path),
                        navigate: None,
                    })
                } else {
                    Ok(CommandRunResult {
                        ok: true,
                        message: None,
                        navigate: None,
                    })
                }
            }
            "new-tab" => {
                let target = NavigateTarget::destination(DestinationKind::AllPages);
                let _ = self.tabs_open(TabsOpenParams {
                    target: target.clone(),
                    title: None,
                    activate: Some(true),
                    replace: None,
                });
                self.emit(ShellEvent::Navigate {
                    target: target.clone(),
                });
                Ok(CommandRunResult {
                    ok: true,
                    message: None,
                    navigate: Some(target),
                })
            }
            "move-page" => Ok(CommandRunResult {
                ok: true,
                message: None,
                navigate: None,
            }),
            "unique-note" => {
                let now = self.clock.now_local();
                let fs = Arc::clone(&self.fs);
                let (created_path, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let path = create_unique_note_path(
                        fs.as_ref(),
                        &mut open.vault,
                        &mut open.index,
                        now,
                        params.argument.as_deref(),
                        None,
                        None,
                    )?;
                    (path, open.vault.root_path().to_string())
                };
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
                let target = NavigateTarget::page(created_path);
                self.emit(ShellEvent::Navigate {
                    target: target.clone(),
                });
                Ok(CommandRunResult {
                    ok: true,
                    message: None,
                    navigate: Some(target),
                })
            }
            "random-note" => {
                self.id_counter = self.id_counter.wrapping_add(1);
                let seed = self
                    .clock
                    .monotonic_ms()
                    .wrapping_add(self.id_counter.wrapping_mul(2_654_435_761));
                let picked = {
                    let open = self.require_vault()?;
                    pick_random_page(&open.index, &PageRandomParams::default(), seed)
                };
                if let Some(pid) = picked.page_id {
                    let target = NavigateTarget::page(pid);
                    self.emit(ShellEvent::Navigate {
                        target: target.clone(),
                    });
                    Ok(CommandRunResult {
                        ok: true,
                        message: None,
                        navigate: Some(target),
                    })
                } else {
                    Ok(CommandRunResult {
                        ok: false,
                        message: Some("No pages found".to_string()),
                        navigate: None,
                    })
                }
            }
            "toggle-theme" => {
                let next_dark = !self.settings.dark;
                let _ = self.set_appearance(&AppearanceParams {
                    dark: Some(next_dark),
                    ..AppearanceParams::default()
                });
                Ok(CommandRunResult {
                    ok: true,
                    message: None,
                    navigate: None,
                })
            }
            "toggle-outline-style" => {
                let next_style = match self.settings.outline_style {
                    crate::protocol::OutlineStyle::Dots => crate::protocol::OutlineStyle::Lines,
                    crate::protocol::OutlineStyle::Lines => crate::protocol::OutlineStyle::Dots,
                };
                let _ = self.set_appearance(&AppearanceParams {
                    outline_style: Some(next_style),
                    ..AppearanceParams::default()
                });
                Ok(CommandRunResult {
                    ok: true,
                    message: None,
                    navigate: None,
                })
            }
            "toggle-focus" => Ok(CommandRunResult {
                ok: true,
                message: Some(
                    match self.settings.language {
                        UiLanguage::Pl => "Przełączono tryb skupienia",
                        UiLanguage::En => "Toggled focus mode",
                        UiLanguage::De => "Fokusmodus umgeschaltet",
                    }
                    .to_string(),
                ),
                navigate: None,
            }),
            "sync-now" => {
                let _ = self.trigger_sync();
                Ok(CommandRunResult {
                    ok: true,
                    message: None,
                    navigate: None,
                })
            }
            "backup-now" => {
                let res = self.backups_create()?;
                Ok(CommandRunResult {
                    ok: res.created,
                    message: Some(res.message),
                    navigate: None,
                })
            }
            "switch-vault" => Ok(CommandRunResult {
                ok: true,
                message: None,
                navigate: None,
            }),
            // The documentation is another notebook, and no command leaves the open one: a host
            // with windows has them save what is typed in it before a `vault` method does.
            "open-docs" => Err(RpcError::new(
                "refused",
                "The documentation is a notebook of its own: open it with vault.openDocs",
            )),
            _ => Err(RpcError::not_found(format!("Unknown command: {id}"))),
        }
    }

    fn tabs_state(&self) -> TabsState {
        TabsState {
            tabs: self.tabs.clone(),
            active_tab_id: self.active_tab_id.clone(),
        }
    }

    fn tabs_open(&mut self, params: TabsOpenParams) -> TabsState {
        if let Some(existing) = self
            .tabs
            .iter()
            .find(|t| same_target(&t.target, &params.target))
        {
            if params.activate != Some(false) {
                self.active_tab_id = existing.id.clone();
            }
            return self.tabs_state();
        }
        let title = params
            .title
            .filter(|t| !t.trim().is_empty())
            .or_else(|| {
                params.target.page_id.as_deref().map(|pid| {
                    self.open
                        .as_ref()
                        .and_then(|o| o.index.note(pid).map(|n| n.title.clone()))
                        .unwrap_or_else(|| paths::page_title(pid).to_string())
                })
            })
            .unwrap_or_else(|| {
                destination_label(params.target.destination, self.settings.language)
            });

        if params.replace == Some(true)
            && let Some(active) = self.tabs.iter_mut().find(|t| t.id == self.active_tab_id)
            && !active.pinned.unwrap_or(false)
        {
            active.title = title;
            active.target = params.target;
            return self.tabs_state();
        }

        let tab_id = self.next_id("tab");
        let tab = TabItem {
            id: tab_id.clone(),
            title,
            target: params.target,
            pinned: None,
        };
        self.tabs.push(tab);
        if params.activate != Some(false) {
            self.active_tab_id = tab_id;
        }
        self.tabs_state()
    }

    fn tabs_close(&mut self, tab_id: &str) -> TabsState {
        if let Some(pos) = self.tabs.iter().position(|t| t.id == tab_id) {
            if self.tabs[pos].pinned.unwrap_or(false) {
                return self.tabs_state();
            }
            let was_active = self.active_tab_id == tab_id;
            self.tabs.remove(pos);
            if was_active && !self.tabs.is_empty() {
                let next_idx = pos.saturating_sub(1).min(self.tabs.len() - 1);
                self.active_tab_id = self.tabs[next_idx].id.clone();
            }
            self.ensure_valid_tabs();
        }
        self.tabs_state()
    }

    fn tabs_select(&mut self, tab_id: &str) -> TabsState {
        if self.tabs.iter().any(|t| t.id == tab_id) {
            self.active_tab_id = tab_id.to_string();
        }
        self.tabs_state()
    }

    fn tabs_pin(&mut self, tab_id: &str, pinned: bool) -> TabsState {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
            tab.pinned = pinned.then_some(true);
        }
        // Keep pinned tabs ordered at the start of the strip
        self.tabs
            .sort_by_key(|t| usize::from(!t.pinned.unwrap_or(false)));
        self.tabs_state()
    }

    fn current_sync_status(&mut self) -> SyncStatus {
        self.refresh_conflict_count();
        self.sync_status.clone()
    }

    fn trigger_sync(&mut self) -> SyncStatus {
        self.refresh_conflict_count();
        let now_local = self.clock.now_local();
        self.sync_status.last_synced_at = clock_time(now_local.time());
        self.sync_status.state = if self.sync_status.conflict_count > 0 {
            SyncStateKind::Conflict
        } else {
            SyncStateKind::Local
        };
        let status = self.sync_status.clone();
        self.emit(ShellEvent::SyncStatus {
            status: status.clone(),
        });
        let toast_id = self.next_id("toast");
        let message = if status.conflict_count > 0 {
            conflicts_detected_message(self.settings.language, status.conflict_count)
        } else {
            match self.settings.language {
                UiLanguage::Pl => {
                    "Sprawdzono lokalny notes (brak zdalnego serwera synchronizacji)".to_string()
                }
                UiLanguage::En => {
                    "Local vault checked (no remote sync server configured)".to_string()
                }
                UiLanguage::De => {
                    "Lokales Notizbuch geprüft (kein Remote-Sync konfiguriert)".to_string()
                }
            }
        };
        let tone = if status.conflict_count > 0 {
            ToastTone::Warning
        } else {
            ToastTone::Neutral
        };
        self.emit(ShellEvent::Toast {
            id: toast_id,
            message,
            tone: Some(tone),
            action_label: None,
            action_command_id: None,
        });
        status
    }

    fn chats_dir_for_root(vault_root: &str) -> String {
        format!("{}/.brulion/chats", vault_root.trim_end_matches('/'))
    }

    fn safe_chat_filename(thread_id: &str) -> String {
        let mut clean: String = thread_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(64)
            .collect();
        if clean.is_empty() {
            clean = "thread".to_string();
        }
        format!("{clean}.json")
    }

    /// The notebook's agents' threads, with the file of each one read from `.brulion/chats/`.
    ///
    /// The threads' own files are read first, in name order, then the conflict copies a sync
    /// left beside them (`<name>.conflict-<device>-<stamp>.json`,
    /// `<name>.sync-conflict-….json`), so a thread's own file always wins over a copy holding the
    /// same thread, whatever order the folder lists them in. Such a copy stays where it is, for
    /// the Sync Center (`conflicts.list`) to resolve. A copy whose thread has no file of its own
    /// is read — its thread is never lost — and the thread is written back to the copy's
    /// original, never into the copy.
    fn load_persisted_agent_threads(
        &mut self,
        vault_root: &str,
    ) -> (Vec<AgentThread>, HashMap<String, ThreadFile>) {
        let (mut loaded, files, mut seen_ids) =
            load_chat_json_threads(self.fs.as_ref(), vault_root);

        // Also import legacy `AI/*.md` conversations written by pre-Rust Brulion (docs/SYNTAX.md §14)
        // when no `.brulion/chats/*.json` thread with the same deterministic ID already exists.
        let default_notes_project = self.default_agent_project(AgentMode::Notes);
        if let Some(open) = self.open.as_mut() {
            let mut ai_files: Vec<(String, i64)> = open
                .vault
                .files()
                .into_iter()
                .filter(|stat| {
                    stat.path.ends_with(".md")
                        && !stat.path.starts_with(".trash/")
                        && brulion_chat::in_folder(&stat.path)
                })
                .map(|stat| (stat.path, stat.mtime))
                .collect();
            ai_files.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

            for (path, mtime_ms) in ai_files {
                let id = format!("ai-note-{}", brulion_text::content_hash(&path));
                if seen_ids.contains(&id) {
                    continue;
                }
                let Some(content) = open.vault.read_text(&path) else {
                    continue;
                };
                let conv = brulion_chat::parse(&content);
                if conv.archived || conv.messages.is_empty() {
                    continue;
                }
                let stem = path
                    .trim_end_matches(".md")
                    .rsplit('/')
                    .next()
                    .unwrap_or(&path);
                let (date_part, topic) = brulion_chat::split_title(stem);
                let title = if !topic.trim().is_empty() {
                    topic
                } else {
                    stem.to_string()
                };
                let has_code_context = !conv.project.is_empty()
                    || !conv.worktree.is_empty()
                    || !conv.branch.is_empty();
                let mode = if has_code_context {
                    AgentMode::Build
                } else {
                    AgentMode::Notes
                };
                let project = if !conv.project.is_empty() {
                    conv.project.clone()
                } else {
                    default_notes_project.clone()
                };
                let branch = (!conv.branch.is_empty()).then(|| conv.branch.clone());
                let worktree_path = (!conv.worktree.is_empty()).then(|| conv.worktree.clone());
                let env_mode = if worktree_path.is_some() {
                    Some("worktree".to_string())
                } else if mode == AgentMode::Notes {
                    Some("notes".to_string())
                } else {
                    None
                };
                let target_device_id = (!conv.computer.is_empty()).then(|| conv.computer.clone());
                let notes_access = (mode == AgentMode::Notes).then_some(true);
                let model = if !conv.partner.is_empty() {
                    conv.partner.clone()
                } else {
                    "Brulion AI".to_string()
                };
                let mut messages = Vec::with_capacity(conv.messages.len());
                let mut last_time_label = date_part;
                for (idx, msg) in conv.messages.iter().enumerate() {
                    let ts = msg
                        .time
                        .map(|dt| {
                            format!(
                                "{:04}-{:02}-{:02} {:02}:{:02}",
                                dt.year(),
                                dt.month(),
                                dt.day(),
                                dt.hour(),
                                dt.minute()
                            )
                        })
                        .unwrap_or_default();
                    if !ts.is_empty() {
                        last_time_label = ts.clone();
                    }
                    messages.push(AgentMessage {
                        id: format!("{id}-m{}", idx + 1),
                        role: match msg.role {
                            brulion_chat::Role::User => AgentMessageRole::User,
                            brulion_chat::Role::Assistant => AgentMessageRole::Assistant,
                        },
                        text: msg.text.clone(),
                        timestamp: ts,
                        thinking: None,
                        work_log: None,
                        plan: None,
                        approval: None,
                        changed_files: None,
                        proposed_changes: None,
                        question: None,
                        drawings: None,
                    });
                }
                seen_ids.insert(id.clone());
                loaded.push(AgentThread {
                    id,
                    title,
                    project,
                    branch,
                    model,
                    mode,
                    state: AgentThreadState::Idle,
                    updated_ago: last_time_label,
                    unread: None,
                    changed_files_count: 0,
                    messages,
                    parent_thread_id: None,
                    fork_from_message_id: None,
                    branch_label: None,
                    updated_at_ms: mtime_ms,
                    notes_access,
                    acp_agent_id: None,
                    acp_session_id: None,
                    worktree_path,
                    env_mode,
                    target_device_id,
                });
            }
        }

        loaded.sort_by(|a, b| {
            b.updated_at_ms
                .cmp(&a.updated_at_ms)
                .then_with(|| a.id.cmp(&b.id))
        });
        (loaded, files)
    }

    /// Follows the threads read again from disk (`files`: their files): a thread in memory and
    /// on disk is the two combined against what this app last read or wrote
    /// ([`merge_thread`]), so a sync's revision shows and nothing changed here is lost.
    fn merge_refreshed_agent_threads(
        &mut self,
        disk_threads: Vec<AgentThread>,
        files: HashMap<String, ThreadFile>,
    ) {
        let mut by_id: HashMap<String, AgentThread> = disk_threads
            .into_iter()
            .map(|t| (t.id.clone(), t))
            .collect();
        let mut merged: Vec<AgentThread> = Vec::with_capacity(by_id.len() + 2);

        for existing in &self.agent_threads {
            let active_in_memory = matches!(
                existing.state,
                AgentThreadState::Working | AgentThreadState::Waiting
            );
            if let Some(disk) = by_id.remove(&existing.id) {
                let base = self.agent_thread_files.get(&existing.id).map(|f| &f.base);
                merged.push(merge_thread(existing, &disk, base));
            } else if active_in_memory {
                merged.push(existing.clone());
            }
        }
        merged.extend(by_id.into_values());
        merged.sort_by(|a, b| {
            b.updated_at_ms
                .cmp(&a.updated_at_ms)
                .then_with(|| a.id.cmp(&b.id))
        });
        self.agent_threads = merged;
        self.agent_thread_files = files;
    }

    /// Reads the threads again when, during the request just handled, the vault reported that a
    /// sync or another program changed one; tells the app (`agent.status`) about each thread
    /// that changed or went away.
    fn follow_changed_agent_threads(&mut self) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        if !std::mem::take(&mut open.threads_changed) {
            return;
        }
        self.reload_agent_threads(None);
    }

    /// Reads the threads again and combines them with the ones in memory
    /// ([`Self::merge_refreshed_agent_threads`]); tells the app (`agent.status`) about each
    /// thread that changed or went away. `decided`: the thread file (a vault path) a decision on
    /// its conflict copy just wrote (`conflicts.resolve`) — the thread it holds is taken as it is
    /// there, never combined again with the version in memory the decision replaced.
    fn reload_agent_threads(&mut self, decided: Option<&str>) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let root = open.vault.root_path().to_string();
        let before = self.agent_threads.clone();
        let (disk_threads, files) = self.load_persisted_agent_threads(&root);
        if let Some(decided) = decided {
            let name = paths::basename(decided);
            let ids: HashSet<&String> = files
                .iter()
                .filter(|(_, file)| file.name == name)
                .map(|(id, _)| id)
                .collect();
            self.agent_threads
                .retain(|thread| !ids.contains(&thread.id));
            self.agent_thread_files.retain(|id, _| !ids.contains(id));
        }
        self.merge_refreshed_agent_threads(disk_threads, files);
        let mut changed: Vec<(String, AgentThreadState)> = self
            .agent_threads
            .iter()
            .filter(|thread| !before.contains(thread))
            .map(|thread| (thread.id.clone(), thread.state))
            .collect();
        changed.extend(
            before
                .iter()
                .filter(|old| !self.agent_threads.iter().any(|t| t.id == old.id))
                .map(|old| (old.id.clone(), AgentThreadState::Idle)),
        );
        let (waiting_count, running_count) = self.agent_counts();
        for (thread_id, state) in changed {
            self.emit(ShellEvent::AgentStatus {
                thread_id,
                state,
                waiting_count,
                running_count,
            });
        }
    }

    /// The file `thread_id` is written to in `dir` and the thread it holds now: the file the
    /// thread was read from or last written to, else one named after the id that is free or
    /// holds this thread — never another thread's file, never a conflict copy, and never a file
    /// (or sibling) kept encrypted by the notebook. `None` when no such safe name is found.
    fn agent_thread_file(
        &self,
        dir: &str,
        thread_id: &str,
    ) -> Option<(String, Option<AgentThread>)> {
        let root = self
            .open
            .as_ref()
            .map(|o| o.vault.root_path())
            .unwrap_or_default();
        agent_thread_file_in_dir(
            self.fs.as_ref(),
            root,
            dir,
            &self.agent_thread_files,
            thread_id,
        )
    }

    /// Writes `thread` to its file in `.brulion/chats/` and returns what was written. When the
    /// file holds a revision this app has not seen (a sync brought another device's), the two
    /// are combined first ([`merge_thread`]) and the thread in memory becomes the result: a
    /// newer revision on disk is never overwritten with an older one.
    fn persist_agent_thread(&mut self, thread: &AgentThread) -> AgentThread {
        self.persist_agent_thread_without(thread, None)
    }

    /// Writes `thread`; the message `withdrawn` goes from its file as well, where two revisions
    /// together otherwise keep every message of both ([`merge_thread`]). Refuses to write
    /// plaintext over or beside an encrypted thread file.
    fn persist_agent_thread_without(
        &mut self,
        thread: &AgentThread,
        withdrawn: Option<&str>,
    ) -> AgentThread {
        let Some(root) = self.open.as_ref().map(|o| o.vault.root_path().to_string()) else {
            return thread.clone();
        };
        let Some(written) = persist_agent_thread_in_dir(
            self.fs.as_ref(),
            &root,
            &mut self.agent_thread_files,
            thread,
            withdrawn,
        ) else {
            return thread.clone();
        };
        if written != *thread
            && let Some(slot) = self.agent_threads.iter_mut().find(|t| t.id == thread.id)
        {
            *slot = written.clone();
        }
        written
    }

    /// Persists owed `agents.recordTurn` payloads directly into `vault_root/.brulion/chats/`
    /// without switching the open notebook or unlocking App Lock (used on app exit).
    ///
    /// * Existing threads are merged against on-disk revisions (preserving concurrent sync edits);
    ///   sync conflict copies are left untouched.
    /// * Deleted/missing threads are skipped (`gone`) and never resurrected.
    /// * Encrypted thread files or `.mdenc`/`.encrypted` siblings are refused (`refused`) without
    ///   writing any plaintext beside them.
    pub fn persist_owed_agent_turns(
        fs: &dyn VaultFs,
        clock: &dyn Clock,
        vault_root: &str,
        turns: &[AgentsRecordTurnParams],
    ) -> PersistOwedTurnsOutcome {
        let mut outcome = PersistOwedTurnsOutcome::default();
        if turns.is_empty() {
            return outcome;
        }
        let trimmed_root = vault_root.trim();
        if trimmed_root.is_empty() || !fs.metadata(trimmed_root).is_some_and(|m| m.is_dir()) {
            outcome.refused = turns.len();
            return outcome;
        }
        let (mut threads, mut thread_files, _) = load_chat_json_threads(fs, trimmed_root);
        let mut id_counter: u64 = 0;

        for params in turns {
            let Some(thread_id) = params
                .thread_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                outcome.refused += 1;
                continue;
            };
            let Some(pos) = threads.iter().position(|t| t.id == thread_id) else {
                let dir = Self::chats_dir_for_root(trimmed_root);
                let preferred = Self::safe_chat_filename(thread_id);
                let pref_path = format!("{dir}/{preferred}");
                let is_encrypted = has_encrypted_legacy_ai_note(fs, trimmed_root, thread_id)
                    || has_encrypted_thread_sibling(fs, &dir, &preferred)
                    || fs
                        .read(&pref_path, THREAD_FILE_LIMIT)
                        .ok()
                        .flatten()
                        .is_some_and(|b| is_encrypted_thread_payload(&b));
                if is_encrypted {
                    outcome.refused += 1;
                } else {
                    outcome.gone += 1;
                }
                continue;
            };
            let now_ms = clock.now_utc_ms();
            let now_label = clock_time(clock.now_local().time());
            let mut next_msg_id = || loop {
                let candidate = Self::fresh_unique_id(clock, &mut id_counter, "msg");
                let collides = threads
                    .iter()
                    .any(|t| t.messages.iter().any(|m| m.id == candidate));
                if !collides {
                    return candidate;
                }
            };
            let mut updated = threads[pos].clone();
            let withdrawn = apply_record_turn_to_thread(
                &mut updated,
                params.clone(),
                now_ms,
                now_label,
                &mut next_msg_id,
            );
            match persist_agent_thread_in_dir(
                fs,
                trimmed_root,
                &mut thread_files,
                &updated,
                withdrawn.as_deref(),
            ) {
                Some(written) => {
                    threads[pos] = written;
                    outcome.persisted += 1;
                }
                None => {
                    outcome.refused += 1;
                }
            }
        }
        outcome
    }

    /// Removes the thread's file: the one it was read from or written to, or the one named
    /// after its id when that holds this thread — never another thread's file. For legacy
    /// `ai-note-*` threads imported from `AI/*.md`, also moves the matching Markdown note to
    /// `.trash/` so it does not resurrect on reload.
    fn delete_persisted_agent_thread(&mut self, thread_id: &str) {
        let Some(root) = self.open.as_ref().map(|o| o.vault.root_path().to_string()) else {
            return;
        };
        let dir = Self::chats_dir_for_root(&root);
        if let Some((name, Some(_))) = self.agent_thread_file(&dir, thread_id) {
            let _ = self.fs.remove_file(&format!("{dir}/{name}"));
        }
        self.agent_thread_files.remove(thread_id);

        if thread_id.starts_with("ai-note-")
            && let Some(open) = self.open.as_mut()
        {
            let matching_paths: Vec<String> = open
                .vault
                .files()
                .into_iter()
                .filter(|stat| {
                    stat.path.ends_with(".md")
                        && !stat.path.starts_with(".trash/")
                        && brulion_chat::in_folder(&stat.path)
                        && format!("ai-note-{}", brulion_text::content_hash(&stat.path))
                            == thread_id
                })
                .map(|stat| stat.path)
                .collect();
            let mut trashed_any = false;
            for ai_path in matching_paths {
                let deleted = delete_path(&mut open.vault, &ai_path, ChangeSource::User);
                if !deleted.trash_path.is_empty() {
                    trashed_any = true;
                    if open.favorites.remove(&ai_path) {
                        save_favorite(&mut open.vault, &ai_path, false);
                    }
                    self.sessions.remove(&ai_path);
                    self.security.lock_page(&ai_path);
                }
            }
            if trashed_any {
                open.sync_events();
                let vault_path = open.vault.root_path().to_string();
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
            }
        }
    }

    fn agents_list(&self) -> AgentsListResult {
        let (waiting_count, running_count) = self.agent_counts();
        AgentsListResult {
            threads: self.agent_threads.clone(),
            waiting_count,
            running_count,
            devices: self.linked_devices.clone(),
        }
    }

    fn default_agent_project(&self, mode: AgentMode) -> String {
        let localized_notes = || match self.settings.language {
            UiLanguage::Pl => "Notatki".to_string(),
            UiLanguage::En => "Notes".to_string(),
            UiLanguage::De => "Notizen".to_string(),
        };
        if mode == AgentMode::Notes {
            localized_notes()
        } else {
            self.open
                .as_ref()
                .map(|o| o.name.clone())
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(localized_notes)
        }
    }

    fn non_empty_trimmed(value: Option<String>) -> Option<String> {
        value.and_then(|raw| {
            let trimmed = raw.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        })
    }

    fn apply_opt_trimmed(target: &mut Option<String>, incoming: Option<String>) {
        if let Some(raw) = incoming {
            let trimmed = raw.trim();
            *target = (!trimmed.is_empty()).then(|| trimmed.to_owned());
        }
    }

    fn agents_send(&mut self, params: AgentsSendParams) -> AgentsSendResult {
        let now_ms = self.clock.now_utc_ms();
        let now_label = clock_time(self.clock.now_local().time());
        let existing_pos = params
            .thread_id
            .as_deref()
            .and_then(|id| self.agent_threads.iter().position(|t| t.id == id));

        let pos = match existing_pos {
            Some(idx) => {
                let thread = &mut self.agent_threads[idx];
                if let Some(project) = Self::non_empty_trimmed(params.project) {
                    thread.project = project;
                }
                if let Some(model) = Self::non_empty_trimmed(params.model) {
                    thread.model = model;
                }
                if let Some(mode) = params.mode {
                    thread.mode = mode;
                }
                if let Some(notes_access) = params.notes_access {
                    thread.notes_access = Some(notes_access);
                }
                Self::apply_opt_trimmed(&mut thread.branch, params.branch);
                Self::apply_opt_trimmed(&mut thread.acp_agent_id, params.acp_agent_id);
                Self::apply_opt_trimmed(&mut thread.acp_session_id, params.acp_session_id);
                Self::apply_opt_trimmed(&mut thread.worktree_path, params.worktree_path);
                Self::apply_opt_trimmed(&mut thread.env_mode, params.env_mode);
                Self::apply_opt_trimmed(&mut thread.target_device_id, params.target_device_id);
                idx
            }
            None => {
                let id = self.next_thread_id();
                let raw_title = params
                    .message
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(match self.settings.language {
                        UiLanguage::Pl => "Nowy wątek",
                        UiLanguage::En => "New thread",
                        UiLanguage::De => "Neuer Thread",
                    });
                let title: String = raw_title.chars().take(48).collect();
                let mode = params.mode.unwrap_or(AgentMode::Notes);
                let project = Self::non_empty_trimmed(params.project)
                    .unwrap_or_else(|| self.default_agent_project(mode));
                let notes_access = params
                    .notes_access
                    .or_else(|| (mode == AgentMode::Notes).then_some(true));
                self.agent_threads.insert(
                    0,
                    AgentThread {
                        id,
                        title,
                        project,
                        branch: Self::non_empty_trimmed(params.branch),
                        model: Self::non_empty_trimmed(params.model)
                            .unwrap_or_else(|| "local-shell".to_string()),
                        mode,
                        state: AgentThreadState::Idle,
                        updated_ago: now_label.clone(),
                        unread: Some(false),
                        changed_files_count: 0,
                        messages: Vec::new(),
                        parent_thread_id: None,
                        fork_from_message_id: None,
                        branch_label: None,
                        updated_at_ms: now_ms,
                        notes_access,
                        acp_agent_id: Self::non_empty_trimmed(params.acp_agent_id),
                        acp_session_id: Self::non_empty_trimmed(params.acp_session_id),
                        worktree_path: Self::non_empty_trimmed(params.worktree_path),
                        env_mode: Self::non_empty_trimmed(params.env_mode),
                        target_device_id: Self::non_empty_trimmed(params.target_device_id),
                    },
                );
                0
            }
        };

        if let Some(decision) = params.approval_decision {
            let reply_id = self.next_message_id();
            let lang = self.settings.language;
            let thread = &mut self.agent_threads[pos];
            for msg in &mut thread.messages {
                if let Some(appr) = msg.approval.as_mut()
                    && appr.id == decision.approval_id
                {
                    appr.resolved = Some(decision.decision);
                    if let Some(plan) = msg.plan.as_mut() {
                        for step in plan {
                            if step.status == AgentPlanStepStatus::Waiting {
                                step.status =
                                    if decision.decision == AgentApprovalDecisionKind::Reject {
                                        AgentPlanStepStatus::Failed
                                    } else {
                                        AgentPlanStepStatus::Done
                                    };
                            }
                        }
                    }
                }
            }
            thread.state = AgentThreadState::Idle;
            thread.unread = Some(false);
            thread.updated_ago = now_label.clone();
            thread.updated_at_ms = now_ms;
            thread.messages.push(AgentMessage {
                id: reply_id,
                role: AgentMessageRole::Assistant,
                text: match (decision.decision, lang) {
                    (AgentApprovalDecisionKind::Reject, UiLanguage::Pl) => {
                        "Zatrzymano operację zgodnie z decyzją użytkownika."
                    }
                    (AgentApprovalDecisionKind::Reject, UiLanguage::De) => {
                        "Vorgang gemäß Benutzerentscheidung gestoppt."
                    }
                    (AgentApprovalDecisionKind::Reject, UiLanguage::En) => {
                        "Stopped operation per user decision."
                    }
                    (_, UiLanguage::Pl) => "Zatwierdzono decyzję w lokalnej sesji.",
                    (_, UiLanguage::De) => "Entscheidung in der lokalen Sitzung bestätigt.",
                    (_, UiLanguage::En) => "Decision recorded in local session.",
                }
                .to_string(),
                timestamp: now_label,
                thinking: None,
                work_log: None,
                plan: None,
                approval: None,
                changed_files: None,
                proposed_changes: None,
                question: None,
                drawings: None,
            });
        } else if let Some(raw_text) = params.message.as_deref()
            && !raw_text.trim().is_empty()
        {
            let text = raw_text.trim().to_string();
            let user_msg_id = self.next_message_id();
            let assistant_msg_id = self.next_message_id();
            let lang = self.settings.language;
            let page_count = self
                .open
                .as_ref()
                .map_or(0, |o| o.vault.markdown_files().len());
            let thread = &mut self.agent_threads[pos];
            thread.messages.push(AgentMessage {
                id: user_msg_id,
                role: AgentMessageRole::User,
                text: text.clone(),
                timestamp: now_label.clone(),
                thinking: None,
                work_log: None,
                plan: None,
                approval: None,
                changed_files: None,
                proposed_changes: None,
                question: None,
                drawings: None,
            });
            let reply_text = match lang {
                UiLanguage::Pl => format!(
                    "Zapisano wiadomość w wątku „{}” (tryb lokalny, {page_count} stron w notesie; brak zewnętrznego dostawcy AI).",
                    thread.project
                ),
                UiLanguage::En => format!(
                    "Recorded message in \"{}\" (local offline shell, {page_count} notes indexed; no external AI provider configured).",
                    thread.project
                ),
                UiLanguage::De => format!(
                    "Nachricht in „{}“ gespeichert (lokaler Offline-Modus, {page_count} Notizen; kein externer KI-Anbieter konfiguriert).",
                    thread.project
                ),
            };
            thread.messages.push(AgentMessage {
                id: assistant_msg_id,
                role: AgentMessageRole::Assistant,
                text: reply_text,
                timestamp: now_label.clone(),
                thinking: None,
                work_log: None,
                plan: None,
                approval: None,
                changed_files: None,
                proposed_changes: None,
                question: None,
                drawings: None,
            });
            thread.state = AgentThreadState::Idle;
            thread.unread = Some(false);
            thread.updated_ago = now_label;
            thread.updated_at_ms = now_ms;
        } else if existing_pos.is_some() {
            let thread = &mut self.agent_threads[pos];
            thread.updated_ago = now_label;
            thread.updated_at_ms = now_ms;
        }

        let thread_snapshot = self.agent_threads[pos].clone();
        let thread_snapshot = self.persist_agent_thread(&thread_snapshot);
        let (waiting_count, running_count) = self.agent_counts();
        self.emit(ShellEvent::AgentStatus {
            thread_id: thread_snapshot.id.clone(),
            state: thread_snapshot.state,
            waiting_count,
            running_count,
        });
        AgentsSendResult {
            thread: thread_snapshot,
        }
    }

    fn agents_fork(&mut self, params: AgentsForkParams) -> Result<AgentsSendResult, RpcError> {
        let Some(src) = self
            .agent_threads
            .iter()
            .find(|t| t.id == params.thread_id)
            .cloned()
        else {
            return Err(RpcError::not_found(format!(
                "Agent thread not found: {}",
                params.thread_id
            )));
        };

        let messages = if let Some(msg_id) = params.from_message_id.as_deref() {
            if let Some(idx) = src.messages.iter().position(|m| m.id == msg_id) {
                src.messages[..=idx].to_vec()
            } else {
                src.messages.clone()
            }
        } else {
            src.messages.clone()
        };

        let now_ms = self.clock.now_utc_ms();
        let now_label = clock_time(self.clock.now_local().time());
        let id = self.next_thread_id();
        let title = params
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{} (fork)", src.title));

        let forked = AgentThread {
            id,
            title,
            project: src.project.clone(),
            branch: src.branch.clone(),
            model: src.model.clone(),
            mode: src.mode,
            state: AgentThreadState::Idle,
            updated_ago: now_label,
            unread: Some(false),
            changed_files_count: src.changed_files_count,
            messages,
            parent_thread_id: Some(src.id.clone()),
            fork_from_message_id: params.from_message_id,
            branch_label: Some(src.title),
            updated_at_ms: now_ms,
            notes_access: src.notes_access,
            acp_agent_id: src.acp_agent_id.clone(),
            acp_session_id: src.acp_session_id.clone(),
            worktree_path: src.worktree_path.clone(),
            env_mode: src.env_mode.clone(),
            target_device_id: src.target_device_id.clone(),
        };
        self.agent_threads.insert(0, forked.clone());
        let forked = self.persist_agent_thread(&forked);
        Ok(AgentsSendResult { thread: forked })
    }

    fn agents_rename(&mut self, params: AgentsRenameParams) -> Result<AgentsSendResult, RpcError> {
        let trimmed = params.title.trim();
        if trimmed.is_empty() {
            return Err(RpcError::invalid_params("Thread title cannot be empty"));
        }
        let Some(thread) = self
            .agent_threads
            .iter_mut()
            .find(|t| t.id == params.thread_id)
        else {
            return Err(RpcError::not_found(format!(
                "Agent thread not found: {}",
                params.thread_id
            )));
        };
        thread.title = trimmed.chars().take(80).collect();
        thread.updated_at_ms = self.clock.now_utc_ms();
        let snapshot = thread.clone();
        let snapshot = self.persist_agent_thread(&snapshot);
        Ok(AgentsSendResult { thread: snapshot })
    }

    fn agents_delete(&mut self, params: AgentsDeleteParams) -> AgentsDeleteResult {
        let before = self.agent_threads.len();
        self.agent_threads.retain(|t| t.id != params.thread_id);
        let deleted = self.agent_threads.len() != before;
        if deleted {
            self.delete_persisted_agent_thread(&params.thread_id);
        }
        AgentsDeleteResult {
            deleted,
            thread_id: params.thread_id,
        }
    }

    fn agents_record_turn(&mut self, params: AgentsRecordTurnParams) -> AgentsSendResult {
        let now_ms = self.clock.now_utc_ms();
        let now_label = clock_time(self.clock.now_local().time());
        let existing_pos = params
            .thread_id
            .as_deref()
            .and_then(|id| self.agent_threads.iter().position(|t| t.id == id));

        let pos = match existing_pos {
            Some(idx) => idx,
            None => {
                let id = Self::non_empty_trimmed(params.thread_id.clone())
                    .unwrap_or_else(|| self.next_thread_id());
                let explicit_title = Self::non_empty_trimmed(params.title.clone());
                let title: String = if let Some(explicit) = explicit_title {
                    explicit.chars().take(80).collect()
                } else {
                    params
                        .user_message
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or("AI Chat")
                        .chars()
                        .take(60)
                        .collect()
                };
                let mode = params.mode.unwrap_or(AgentMode::Notes);
                let project = Self::non_empty_trimmed(params.project.clone())
                    .unwrap_or_else(|| self.default_agent_project(mode));
                let notes_access = params
                    .notes_access
                    .or_else(|| (mode == AgentMode::Notes).then_some(true));
                self.agent_threads.insert(
                    0,
                    AgentThread {
                        id,
                        title,
                        project,
                        branch: Self::non_empty_trimmed(params.branch.clone()),
                        model: Self::non_empty_trimmed(params.model.clone())
                            .unwrap_or_else(|| "ai".to_string()),
                        mode,
                        state: AgentThreadState::Idle,
                        updated_ago: now_label.clone(),
                        unread: Some(false),
                        changed_files_count: 0,
                        messages: Vec::new(),
                        parent_thread_id: Self::non_empty_trimmed(params.parent_thread_id.clone()),
                        fork_from_message_id: Self::non_empty_trimmed(
                            params.fork_from_message_id.clone(),
                        ),
                        branch_label: Self::non_empty_trimmed(params.branch_label.clone()),
                        updated_at_ms: now_ms,
                        notes_access,
                        acp_agent_id: Self::non_empty_trimmed(params.acp_agent_id.clone()),
                        acp_session_id: Self::non_empty_trimmed(params.acp_session_id.clone()),
                        worktree_path: Self::non_empty_trimmed(params.worktree_path.clone()),
                        env_mode: Self::non_empty_trimmed(params.env_mode.clone()),
                        target_device_id: Self::non_empty_trimmed(params.target_device_id.clone()),
                    },
                );
                0
            }
        };

        let mut next_ids: Vec<String> = Vec::new();
        let needs_user = params
            .user_message
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());
        let needs_assistant = params
            .assistant_message
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
            || params.proposed_changes.is_some()
            || params.question.is_some()
            || params.drawings.is_some();
        if needs_user {
            next_ids.push(self.next_message_id());
        }
        if needs_assistant {
            next_ids.push(self.next_message_id());
        }
        let mut id_iter = next_ids.into_iter();
        let mut next_msg_id = || id_iter.next().unwrap_or_default();

        let withdrawn = apply_record_turn_to_thread(
            &mut self.agent_threads[pos],
            params,
            now_ms,
            now_label,
            &mut next_msg_id,
        );
        let snapshot = self.agent_threads[pos].clone();
        let snapshot = self.persist_agent_thread_without(&snapshot, withdrawn.as_deref());
        AgentsSendResult { thread: snapshot }
    }

    fn settings_set(&mut self, params: SettingsSetParams) -> AppSettingsSnapshot {
        let prev_language = self.settings.language;
        let prev_dark = self.settings.dark;
        let prev_new_look = self.settings.new_look;
        let prev_accent = self.settings.accent;
        let prev_custom_accent = self.settings.custom_accent.clone();
        let prev_light_surface = self.settings.light_surface.clone();
        let prev_dark_surface = self.settings.dark_surface.clone();
        let prev_outline = self.settings.outline_style;
        let prev_reduce = self.settings.reduce_motion;
        let prev_scale = self.settings.interface_scale;
        let prev_density = self.settings.density;
        let prev_ui_font = self.settings.ui_font.clone();
        let prev_reading_font = self.settings.reading_font.clone();
        let prev_mono_font = self.settings.mono_font.clone();

        let patch = params.patch;
        if let Some(language) = patch.language {
            self.settings.language = language;
            self.sync_translator();
            self.spell.sync_ui_language(language);
            if language != prev_language {
                self.relocalize_tabs();
            }
        }
        if let Some(mode) = patch.theme_mode {
            self.settings.theme_mode = mode;
            match mode {
                ThemeMode::Light => self.settings.dark = false,
                ThemeMode::Dark => self.settings.dark = true,
                ThemeMode::System => {
                    if let Some(dark) = patch.dark {
                        self.settings.dark = dark;
                    }
                }
            }
        } else if let Some(dark) = patch.dark {
            self.settings.dark = dark;
            self.settings.theme_mode = if dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            };
        }
        if let Some(light_surface) = patch.light_surface.as_deref() {
            self.settings.light_surface = normalize_light_surface(light_surface);
            if !self.settings.dark && patch.new_look.is_none() {
                self.settings.new_look = self.settings.light_surface == "papier2";
            }
        }
        if let Some(dark_surface) = patch.dark_surface.as_deref() {
            self.settings.dark_surface = normalize_dark_surface(dark_surface);
            if self.settings.dark && patch.new_look.is_none() {
                self.settings.new_look = self.settings.dark_surface == "nocny2";
            }
        }
        if let Some(new_look) = patch.new_look {
            self.settings.new_look = new_look;
        }
        if let Some(accent) = patch.accent {
            self.settings.accent = accent;
        }
        if let Some(custom_accent) = patch.custom_accent.as_deref() {
            self.settings.custom_accent = brulion_app_ui::palette::normalize_color(custom_accent);
        }
        if let Some(outline_style) = patch.outline_style {
            self.settings.outline_style = outline_style;
        }
        if let Some(reduce_motion) = patch.reduce_motion {
            self.settings.reduce_motion = reduce_motion;
        }
        if let Some(scale) = patch.interface_scale {
            self.settings.interface_scale = normalize_interface_scale(scale);
        }
        if let Some(width) = patch.sidebar_width {
            self.settings.sidebar_width = width.clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);
        }
        if let Some(show_all) = patch.show_all_file_types {
            self.settings.show_all_file_types = show_all;
        }
        if let Some(density) = patch.density {
            self.settings.density = density;
        }
        if let Some(font) = patch.ui_font.as_deref() {
            self.settings.ui_font = sanitize_font_name(font);
        }
        if let Some(font) = patch.reading_font.as_deref() {
            self.settings.reading_font = sanitize_font_name(font);
        }
        if let Some(font) = patch.mono_font.as_deref() {
            self.settings.mono_font = sanitize_font_name(font);
        }
        if let Some(default_note_mode) = patch.default_note_mode {
            self.settings.default_note_mode = default_note_mode;
        }
        if let Some(reminders_enabled) = patch.reminders_enabled {
            self.settings.reminders_enabled = reminders_enabled;
        }
        if let Some(snooze_minutes) = patch.snooze_minutes {
            self.settings.snooze_minutes =
                snooze_minutes.clamp(MIN_SNOOZE_MINUTES, MAX_SNOOZE_MINUTES);
        }
        if let Some(alarm_ring_minutes) = patch.alarm_ring_minutes {
            self.settings.alarm_ring_minutes =
                alarm_ring_minutes.clamp(MIN_ALARM_RING_MINUTES, MAX_ALARM_RING_MINUTES);
        }
        if let Some(notify_missed) = patch.notify_missed {
            self.settings.notify_missed = notify_missed;
        }
        if let Some(background_check_minutes) = patch.background_check_minutes {
            self.settings.background_check_minutes =
                normalize_background_check_minutes(background_check_minutes);
        }
        if let Some(reminder_sound) = patch.reminder_sound {
            self.settings.reminder_sound = reminder_sound.normalized();
        }
        if let Some(alarm_sound) = patch.alarm_sound {
            self.settings.alarm_sound = alarm_sound.normalized();
        }
        // Milestone 7: Editor settings
        if let Some(v) = patch.editor_source_mode {
            self.settings.editor_source_mode = v;
        }
        if let Some(font) = patch.editor_font.as_deref() {
            self.settings.editor_font = sanitize_font_name(font);
        }
        if let Some(size) = patch.editor_font_size {
            self.settings.editor_font_size = normalize_editor_font_size(size);
        }
        if let Some(spacing) = patch.editor_line_spacing {
            self.settings.editor_line_spacing = normalize_editor_line_spacing(spacing);
        }
        if let Some(width) = patch.editor_width.as_deref() {
            self.settings.editor_width = normalize_editor_width(width);
        }
        if let Some(v) = patch.task_status_history {
            self.settings.task_status_history = v;
        }
        if let Some(v) = patch.word_count_shown {
            self.settings.word_count_shown = v;
        }
        if let Some(v) = patch.typewriter_scrolling {
            self.settings.typewriter_scrolling = v;
        }
        if let Some(v) = patch.picture_frames {
            self.settings.picture_frames = v;
        }
        if let Some(v) = patch.light_picture_backing {
            self.settings.light_picture_backing = v;
        }
        if let Some(v) = patch.code_line_numbers {
            self.settings.code_line_numbers = v;
        }
        if let Some(v) = patch.web_pictures_shown {
            self.settings.web_pictures_shown = v;
        }
        if let Some(v) = patch.auto_load_x_embeds {
            self.settings.auto_load_x_embeds = v;
        }
        if let Some(v) = patch.auto_load_youtube_embeds {
            self.settings.auto_load_youtube_embeds = v;
        }
        if let Some(v) = patch.auto_load_media_embeds {
            self.settings.auto_load_media_embeds = v;
        }
        if let Some(v) = patch.auto_load_social_embeds {
            self.settings.auto_load_social_embeds = v;
        }
        if let Some(v) = patch.auto_load_link_previews {
            self.settings.auto_load_link_previews = v;
        }
        if let Some(v) = patch.properties_expanded {
            self.settings.properties_expanded = v;
        }
        if let Some(v) = patch.vim_mode {
            self.settings.vim_mode = v;
        }
        // Milestone 7: Media OCR / Semantic / Whisper
        if let Some(v) = patch.ocr_enabled {
            self.settings.ocr_enabled = v;
        }
        if let Some(formats) = patch.ocr_formats.as_deref() {
            self.settings.ocr_formats = normalize_ocr_formats(formats);
        }
        if let Some(langs) = patch.ocr_languages.as_deref() {
            self.settings.ocr_languages = langs.trim().to_string();
        }
        if let Some(model) = patch.semantic_model.as_deref() {
            self.settings.semantic_model = model.trim().to_string();
        }
        if let Some(v) = patch.semantic_auto_index {
            self.settings.semantic_auto_index = v;
        }
        if let Some(model) = patch.whisper_model.as_deref() {
            self.settings.whisper_model = model.trim().to_string();
        }
        if let Some(lang) = patch.whisper_language.as_deref() {
            self.settings.whisper_language = lang.trim().to_string();
        }
        if let Some(v) = patch.whisper_auto_transcribe {
            self.settings.whisper_auto_transcribe = v;
        }
        if let Some(v) = patch.whisper_live_dictation {
            self.settings.whisper_live_dictation = v;
        }
        // Milestone 7: Extensions notifications
        if let Some(v) = patch.extension_notifications {
            self.settings.extension_notifications = v;
        }
        // Milestone 7: App Lock & Privacy
        if let Some(v) = patch.biometric_unlock {
            self.settings.biometric_unlock = v;
        }
        if let Some(sec) = patch.screen_security {
            self.settings.screen_security = sec;
        }
        if let Some(bg_mins) = patch.background_lock_minutes {
            let norm = normalize_background_lock_minutes(bg_mins);
            self.settings.background_lock_minutes = norm;
            self.security.set_background_lock_minutes(norm);
        }
        if let Some(key_mins) = patch.encryption_key_timeout_minutes {
            let norm = normalize_encryption_key_timeout_minutes(key_mins);
            self.settings.encryption_key_timeout_minutes = norm;
            let now = self.moment();
            if self.security.set_secrets_timeout_minutes(norm, now) {
                self.encrypted_notes_time_over();
            }
        }
        if let Some(mode) = &patch.android_share_target_mode {
            self.settings.android_share_target_mode = normalize_android_share_mode(mode);
        }
        if let Some(immediate) = patch.android_share_immediate {
            self.settings.android_share_immediate = immediate;
        }
        if let Some(enabled) = patch.android_background_check_enabled {
            self.settings.android_background_check_enabled = enabled;
        }
        if let Some(mins) = patch.android_background_check_minutes {
            self.settings.android_background_check_minutes = normalize_android_bg_minutes(mins);
        }
        if let Some(enabled) = patch.android_agent_service_enabled {
            self.settings.android_agent_service_enabled = enabled;
        }
        if let Some(enabled) = patch.android_native_spellcheck {
            self.settings.android_native_spellcheck = enabled;
        }
        if let Some(uri) = &patch.android_reminder_ringtone_uri {
            self.settings.android_reminder_ringtone_uri = uri.trim().to_owned();
        }
        if let Some(title) = &patch.android_reminder_ringtone_title {
            self.settings.android_reminder_ringtone_title = title.trim().to_owned();
        }
        if let Some(uri) = &patch.android_alarm_ringtone_uri {
            self.settings.android_alarm_ringtone_uri = uri.trim().to_owned();
        }
        if let Some(title) = &patch.android_alarm_ringtone_title {
            self.settings.android_alarm_ringtone_title = title.trim().to_owned();
        }
        if let Some(uri) = &patch.android_saf_tree_uri {
            self.settings.android_saf_tree_uri = uri.trim().to_owned();
        }
        if let Some(name) = &patch.android_saf_folder_name {
            self.settings.android_saf_folder_name = name.trim().to_owned();
        }

        if self.settings.dark != prev_dark
            || self.settings.new_look != prev_new_look
            || self.settings.accent != prev_accent
            || self.settings.custom_accent != prev_custom_accent
            || self.settings.light_surface != prev_light_surface
            || self.settings.dark_surface != prev_dark_surface
            || self.settings.outline_style != prev_outline
            || self.settings.reduce_motion != prev_reduce
            || self.settings.interface_scale != prev_scale
            || self.settings.density != prev_density
            || self.settings.ui_font != prev_ui_font
            || self.settings.reading_font != prev_reading_font
            || self.settings.mono_font != prev_mono_font
        {
            self.emit_theme_changed();
        }

        self.bump_state_revision();
        self.emit(ShellEvent::SettingsChanged {
            settings: Box::new(self.settings.clone()),
        });

        self.settings.clone()
    }

    fn extensions_list_result(&mut self) -> ExtensionsListResult {
        let fs = Arc::clone(&self.fs);
        let customized = {
            let vault = self.open.as_ref().map(|o| &o.vault);
            list_customized_builtins(fs.as_ref(), vault)
        };
        let lang = self.settings.language;
        let dark = self.settings.dark;
        match self.open.as_mut() {
            Some(open) => {
                let root = open.vault.root_path().to_string();
                build_extensions_list(
                    fs.as_ref(),
                    Some(&root),
                    Some(&mut open.vault),
                    Some(&open.index),
                    &self.extension_enabled,
                    &customized,
                    &mut self.ext_runtime,
                    lang,
                    dark,
                )
            }
            None => build_extensions_list(
                fs.as_ref(),
                None,
                None,
                None,
                &self.extension_enabled,
                &customized,
                &mut self.ext_runtime,
                lang,
                dark,
            ),
        }
    }

    /// Switches the extension `id` of `extensions.list` on or off, without a word to the user.
    fn switch_extension(
        &mut self,
        id: &str,
        enabled: bool,
    ) -> Result<crate::protocol::ExtensionSummary, RpcError> {
        let list = self.extensions_list_result();
        let wanted = canonical_extension_id(id);
        let mut found = list
            .extensions
            .into_iter()
            .find(|ext| ext.id == id || ext.id == wanted)
            .ok_or_else(|| RpcError::not_found(format!("Extension not found: {id}")))?;

        let vault_root = self.open.as_ref().map(|o| o.vault.root_path().to_string());
        set_extension_enabled_state(
            &mut self.extension_enabled,
            vault_root.as_deref(),
            &found.id,
            enabled,
        );
        found.enabled = enabled;
        self.bump_state_revision();
        let rev = self.ext_runtime.bump_revision();
        self.emit(ShellEvent::ExtensionsChanged { revision: rev });
        self.emit_theme_changed();
        Ok(found)
    }

    fn extensions_toggle(
        &mut self,
        params: &ExtensionsToggleParams,
    ) -> Result<ExtensionsToggleResult, RpcError> {
        let found = self.switch_extension(&params.id, params.enabled)?;
        let toast_id = self.next_id("toast");
        let message = match (params.enabled, self.settings.language) {
            (true, UiLanguage::Pl) => format!("Włączono rozszerzenie {}", found.name),
            (false, UiLanguage::Pl) => format!("Wyłączono rozszerzenie {}", found.name),
            (true, UiLanguage::En) => format!("Enabled extension {}", found.name),
            (false, UiLanguage::En) => format!("Disabled extension {}", found.name),
            (true, UiLanguage::De) => format!("Erweiterung {} aktiviert", found.name),
            (false, UiLanguage::De) => format!("Erweiterung {} deaktiviert", found.name),
        };
        self.emit(ShellEvent::Toast {
            id: toast_id,
            message,
            tone: Some(ToastTone::Neutral),
            action_label: None,
            action_command_id: None,
        });

        Ok(ExtensionsToggleResult { extension: found })
    }

    /// `extensions.approveVersion`: approves the version of `expectedHash` and, with `enable`,
    /// switches the extension on when that is still the version on disk.
    fn extensions_approve_version_impl(
        &mut self,
        params: &crate::protocol::ExtensionApproveVersionParams,
    ) -> Result<crate::protocol::ExtensionApproveVersionResult, RpcError> {
        let root = self
            .open
            .as_ref()
            .map(|o| o.vault.root_path().to_owned())
            .ok_or_else(RpcError::vault_not_open)?;
        let lang = self.settings.language;
        let now_ms = self.clock.now_utc_ms();
        // From here on by its id in `extensions.list`: what is approved is what is switched on.
        let mut params = params.clone();
        let mut title = params.id.clone();
        if let Some((id, name)) = crate::extensions_m9b::resolve_extension(
            self.fs.as_ref(),
            &root,
            self.open.as_ref().map(|o| &o.index),
            &params,
            lang,
        )? {
            title = one_line_label(&name, &id);
            params.id = id;
        }
        let approved = with_newest(|| {
            crate::extensions_m9b::extensions_approve_version(
                self.fs.as_ref(),
                &root,
                self.open.as_ref().map(|o| &o.index),
                &params,
                lang,
                now_ms,
            )
        })?;
        if approved.outcome != "ok" || params.enable != Some(true) {
            let rev = self.ext_runtime.bump_revision();
            self.emit(ShellEvent::ExtensionsChanged { revision: rev });
            self.emit_theme_changed();
            return Ok(approved);
        }

        // The version that was shown, and no other: what is on disk now is compared once more.
        let still_approved = crate::extensions_m9b::is_version_on_disk(
            self.fs.as_ref(),
            &root,
            self.open.as_ref().map(|o| &o.index),
            &params,
            lang,
        );
        let switched = if still_approved {
            self.switch_extension(&params.id, true).map(|_| ())
        } else {
            Ok(())
        };
        if !still_approved || switched.is_err() {
            let rev = self.ext_runtime.bump_revision();
            self.emit(ShellEvent::ExtensionsChanged { revision: rev });
        }
        Ok(crate::extensions_m9b::approved_and_enabled(
            approved,
            &title,
            still_approved,
            switched,
            lang,
        ))
    }

    fn extension_contributions(
        &mut self,
        params: &crate::protocol::ExtensionContributionsParams,
    ) -> crate::protocol::ExtensionContributionsResult {
        let overlay = self.current_extension_overlay(self.settings.dark);
        let lang = self.settings.language;
        let ext_runtime = &self.ext_runtime;
        crate::extensions_m9b::extensions_contributions(
            &self.extension_enabled,
            self.open.as_ref().map(|o| o.vault.root_path()),
            &|extension, command| {
                builtin_commands(ext_runtime, extension, lang)
                    .iter()
                    .any(|c| c.id == command)
            },
            &overlay.contributions,
            params,
            lang,
            ext_runtime
                .revision()
                .saturating_add(self.ext_question_serial),
        )
    }

    /// Runs an item the extensions have in the app's places now; one that is not there (any more)
    /// is an error.
    fn extensions_activate_contribution_impl(
        &mut self,
        params: &crate::protocol::ExtensionActivateContributionParams,
    ) -> Result<crate::protocol::ExtensionActivateContributionResult, RpcError> {
        let done =
            |ok: bool, message: String| crate::protocol::ExtensionActivateContributionResult {
                ok,
                message,
                open_destination: None,
                open_page_id: None,
                insert_text: None,
                question: None,
            };
        let lang = self.settings.language;
        let extension = canonical_extension_id(&params.extension);
        let item = self
            .extension_contributions(&crate::protocol::ExtensionContributionsParams::default())
            .items
            .into_iter()
            .find(|c| {
                (c.extension == params.extension || c.extension == extension) && c.id == params.id
            });
        let Some(item) = item else {
            let switched_off = self
                .extensions_list_result()
                .extensions
                .iter()
                .any(|e| (e.id == params.extension || e.id == extension) && !e.enabled);
            if switched_off {
                return Ok(done(
                    false,
                    crate::extensions_m9b::extension_disabled_message(&params.extension, lang),
                ));
            }
            return Err(RpcError::not_found(match lang {
                UiLanguage::Pl => format!("Nie ma polecenia „{}/{}”.", extension, params.id),
                UiLanguage::De => {
                    format!("Den Befehl „{}/{}“ gibt es nicht.", extension, params.id)
                }
                UiLanguage::En => format!("There is no command “{}/{}”.", extension, params.id),
            }));
        };
        let ran = |run: ExtensionsRunCommandResult| {
            crate::protocol::ExtensionActivateContributionResult {
                question: run.question,
                ..done(run.ok, run.message)
            }
        };
        let target = item.target.clone().unwrap_or_default();
        Ok(match item.action_kind.as_deref() {
            Some("command") => {
                // What the item's place gives its command: the block, the selection, the tree's
                // row, the share (docs/EXTENSIONS.md "Items of the UI").
                let context = crate::ext_command::CommandContext::for_item(&item.slot, params);
                ran(self.run_extension_command(
                    &item.extension,
                    if target.is_empty() { &item.id } else { &target },
                    &context,
                    self.clock.now_local(),
                    Vec::new(),
                )?)
            }
            Some("app") => ran(self.run_gym_set_item(Vec::new())?),
            Some("view") => crate::protocol::ExtensionActivateContributionResult {
                open_destination: Some(format!(
                    "extension:{}:{}",
                    item.extension,
                    if target.is_empty() { "main" } else { &target }
                )),
                ..done(true, item.label)
            },
            Some("page") => crate::protocol::ExtensionActivateContributionResult {
                open_page_id: item.target,
                ..done(true, item.label)
            },
            Some("insert") => crate::protocol::ExtensionActivateContributionResult {
                insert_text: item.target,
                ..done(true, item.label)
            },
            // (`run`, a command of the palette, is the window's to run; a text does nothing.)
            _ => done(
                false,
                match lang {
                    UiLanguage::Pl => format!("„{}” nie da się tu uruchomić.", item.label),
                    UiLanguage::De => {
                        format!("„{}“ kann hier nicht ausgeführt werden.", item.label)
                    }
                    UiLanguage::En => format!("“{}” cannot be run here.", item.label),
                },
            ),
        })
    }

    /// The Gym's item "Log workout set" with the answers it has so far: its next question, or the
    /// set written into today's journal.
    fn run_gym_set_item(
        &mut self,
        answered: Vec<crate::ext_command::AnsweredQuestion>,
    ) -> Result<ExtensionsRunCommandResult, RpcError> {
        const EXTENSION: &str = "silownia";
        let lang = self.settings.language;
        let ctx = self.planning_context();
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let vault_root = open.vault.root_path().to_string();
        if !is_extension_enabled_for_vault(
            &self.extension_enabled,
            Some(&vault_root),
            EXTENSION,
            Some(&open.index),
        ) {
            return Ok(ExtensionsRunCommandResult {
                ok: false,
                message: crate::extensions_m9b::extension_disabled_message(EXTENSION, lang),
                question: None,
            });
        }
        let (unit, exercises) =
            crate::gym::own_exercises(&mut open.vault, &open.index, ctx.now_local.date());
        self.open_notes()?.check_day(ctx.now_local.date())?;
        let answers: Vec<&JsonValue> = answered.iter().map(|a| &a.answer).collect();
        let set = match crate::gym_set_item::next(&exercises, unit, &answers, lang)? {
            crate::gym_set_item::Step::Ask(question) => {
                self.ext_question_serial = self.ext_question_serial.saturating_add(1);
                let waiting = crate::ext_command::pending(
                    crate::ext_command::Asker::GymSet,
                    self.ext_question_serial,
                    &vault_root,
                    EXTENSION,
                    "",
                    &crate::ext_command::CommandContext::default(),
                    ctx.now_local,
                    answered,
                    question,
                );
                let question = crate::ext_command::question_dto(
                    &waiting,
                    &builtin_extension_title(EXTENSION, lang),
                );
                self.ext_waiting_command = Some(waiting);
                return Ok(ExtensionsRunCommandResult {
                    ok: true,
                    message: String::new(),
                    question: Some(question),
                });
            }
            crate::gym_set_item::Step::Log(set) => set,
        };
        log_gym_set(&mut self.open_notes()?, &set, &ctx)?;
        self.emit(ShellEvent::VaultChanged {
            vault_path: vault_root,
            reason: VaultChangeReason::Journal,
        });
        Ok(ExtensionsRunCommandResult {
            ok: true,
            message: crate::gym_set_item::logged(
                &set.exercise,
                &crate::gym::format_set_fragment(&set, unit, lang),
                lang,
            ),
            question: None,
        })
    }

    fn extensions_render_view_impl(
        &mut self,
        params: &crate::protocol::ExtensionSandboxRenderViewParams,
    ) -> crate::protocol::ExtensionSandboxRenderViewResult {
        // Run real compiled WASM plugins (`wasm:<rel_path>`) and explicit built-in plugin views
        // (e.g. `nawyki/dzien`, `silownia/progress` from ```view blocks and Inspector panels) in
        // `wasmi` identically on Desktop, Android, and Browser WASM!
        let ext_id_trimmed = params.extension_id.trim();
        let explicit_view = params
            .view_id
            .as_deref()
            .map(str::trim)
            .is_some_and(|v| !v.is_empty() && v != "main");
        let is_builtin_wasm = explicit_view
            && brulion_wasm_plugins::builtin_wasm_plugin(
                crate::ext_registry::canonical_extension_id(ext_id_trimmed),
            )
            .is_some();
        if ext_id_trimmed.starts_with("wasm:") || is_builtin_wasm {
            let fs = Arc::clone(&self.fs);
            let clock = Arc::clone(&self.clock);
            let time_zone = self.time_zone.clone();
            let lang = self.settings.language;
            let rendered = if let Some(open) = self.open.as_mut() {
                let root = open.vault.root_path().to_string();
                self.ext_runtime
                    .render_wasm_view(
                        fs,
                        clock,
                        time_zone,
                        &root,
                        &mut open.vault,
                        &mut open.index,
                        &self.extension_enabled,
                        params,
                        lang,
                    )
                    .map(|(res, mutated)| (res, mutated, root))
            } else {
                None
            };
            if let Some((res, mutated, vault_path)) = rendered {
                if mutated {
                    self.emit(ShellEvent::VaultChanged {
                        vault_path,
                        reason: VaultChangeReason::Pages,
                    });
                }
                return res;
            }
        }
        let item = params
            .action
            .as_deref()
            .and_then(|a| crate::extensions_m9b::sandbox_action_item(&params.extension_id, a));
        let ran = item.map(|id| {
            self.extensions_activate_contribution_impl(
                &crate::protocol::ExtensionActivateContributionParams {
                    extension: params.extension_id.clone(),
                    id: id.to_owned(),
                    ..Default::default()
                },
            )
            .unwrap_or_else(|error| {
                crate::protocol::ExtensionActivateContributionResult {
                    ok: false,
                    message: error.message,
                    open_destination: None,
                    open_page_id: None,
                    insert_text: None,
                    question: None,
                }
            })
        });
        let vault_root = self.open.as_ref().map(|o| o.vault.root_path());
        let index = self.open.as_ref().map(|o| &o.index);
        let date = self.clock.now_local().date();
        crate::extensions_m9b::extensions_sandbox_render_view(
            &self.extension_enabled,
            vault_root,
            index,
            params,
            ran,
            self.settings.language,
            date,
        )
    }

    fn extensions_run_command(
        &mut self,
        params: &ExtensionsRunCommandParams,
    ) -> Result<ExtensionsRunCommandResult, RpcError> {
        let started = self.clock.now_local();
        let context =
            crate::ext_command::CommandContext::on_page(params.page.as_deref().unwrap_or_default());
        self.run_extension_command(
            &params.extension_id,
            &params.command_id,
            &context,
            started,
            Vec::new(),
        )
    }

    /// Goes on with the command that asked question `params.serial`; an error when none waits
    /// for that answer.
    fn answer_waiting_command(
        &mut self,
        params: &crate::protocol::ExtensionAnswerQuestionParams,
    ) -> Result<crate::protocol::ExtensionAnswerQuestionResult, RpcError> {
        let Some(waiting) = self
            .ext_waiting_command
            .take_if(|w| w.serial == params.serial)
        else {
            return Err(RpcError::not_found(match self.settings.language {
                UiLanguage::Pl => "To pytanie nie czeka już na odpowiedź. Nic nie zapisano.",
                UiLanguage::De => {
                    "Diese Frage wartet nicht mehr auf eine Antwort. Nichts wurde gespeichert."
                }
                UiLanguage::En => {
                    "This question is no longer waiting for an answer. Nothing was saved."
                }
            }));
        };
        let ended = |ok: bool, message: String| {
            Ok(crate::protocol::ExtensionAnswerQuestionResult {
                ok,
                message,
                next_question: None,
            })
        };
        if params.cancelled {
            // (Nothing of the command was written yet.)
            return ended(true, String::new());
        }
        let same_notebook = self
            .open
            .as_ref()
            .is_some_and(|o| o.vault.root_path() == waiting.vault_root);
        if !same_notebook {
            return ended(
                false,
                match self.settings.language {
                    UiLanguage::Pl => {
                        "Polecenie przerwane: otwarto inny notatnik. Nic nie zapisano.".to_owned()
                    }
                    UiLanguage::De => "Der Befehl wurde beendet: Ein anderes Notizbuch ist \
                                       geöffnet. Nichts wurde gespeichert."
                        .to_owned(),
                    UiLanguage::En => {
                        "The command ended: another notebook is open. Nothing was saved.".to_owned()
                    }
                },
            );
        }
        let answer = if let Some(choice) = &params.choice {
            JsonValue::String(choice.clone())
        } else if let Some(text) = &params.text {
            JsonValue::String(text.clone())
        } else if let Some(form) = &params.form_values {
            JsonValue::Object(form.clone())
        } else {
            JsonValue::Null
        };
        let answered = waiting.answered_with(answer);
        let run = match waiting.asker {
            crate::ext_command::Asker::Plugin => self.run_extension_command(
                &waiting.extension_id,
                &waiting.command_id,
                &waiting.context,
                waiting.started,
                answered,
            )?,
            crate::ext_command::Asker::GymSet => self.run_gym_set_item(answered)?,
        };
        Ok(crate::protocol::ExtensionAnswerQuestionResult {
            ok: run.ok,
            message: run.message,
            next_question: run.question,
        })
    }

    /// Runs a command of a built-in extension or of a WASM plugin note, with the questions it
    /// asked so far answered from `answered` (`crate::ext_command`). Luau from the notebook has
    /// no engine here: the desktop and Android apps run it in their VM, the browser edition says
    /// it cannot.
    fn run_extension_command(
        &mut self,
        extension_id: &str,
        command_id: &str,
        context: &crate::ext_command::CommandContext,
        started: jiff::civil::DateTime,
        answered: Vec<crate::ext_command::AnsweredQuestion>,
    ) -> Result<ExtensionsRunCommandResult, RpcError> {
        let refused = |message: String| {
            Ok(ExtensionsRunCommandResult {
                ok: false,
                message,
                question: None,
            })
        };
        let lang = self.settings.language;
        let wanted = canonical_extension_id(extension_id);

        // User WASM plugin notes (`wasm:<rel_path>`) are verified once directly against disk so
        // companion `.wasm` binaries are read at most once and executed from the exact verified
        // byte buffer (preventing double-read TOCTOU).
        if let Some(rel_path) = wanted.strip_prefix("wasm:") {
            let (vault_root, ext_name, enabled) = {
                let Some(open) = self.open.as_ref() else {
                    return Err(RpcError::not_found(format!(
                        "Extension not found: {extension_id}"
                    )));
                };
                let Some(note) = open.index.note(rel_path) else {
                    return Err(RpcError::not_found(format!(
                        "Extension not found: {extension_id}"
                    )));
                };
                let content_arc = open.index.content(rel_path);
                let content = content_arc.as_deref().unwrap_or("");
                if !is_wasm_plugin_folder(rel_path) || !is_wasm_plugin_page(rel_path, note, content)
                {
                    return Err(RpcError::not_found(format!(
                        "Extension not found: {extension_id}"
                    )));
                }
                let root = open.vault.root_path().to_string();
                let enabled = is_extension_enabled_for_vault(
                    &self.extension_enabled,
                    Some(&root),
                    wanted,
                    Some(&open.index),
                );
                let title = paths::page_title(&paths::normalize(rel_path)).to_string();
                (root, title, enabled)
            };
            if !enabled {
                return refused(match lang {
                    UiLanguage::Pl => format!("Rozszerzenie {ext_name} jest wyłączone"),
                    UiLanguage::En => format!("Extension {ext_name} is disabled"),
                    UiLanguage::De => format!("Erweiterung {ext_name} ist deaktiviert"),
                });
            }
            let approval = {
                let open = self.open.as_ref().ok_or_else(RpcError::vault_not_open)?;
                verify_extension_approval(
                    self.fs.as_ref(),
                    &vault_root,
                    rel_path,
                    Some(&open.index),
                )
            };
            let approved = match approval {
                ExtensionApproval::Approved(approved) => approved,
                ExtensionApproval::NotApproved => {
                    return refused(match lang {
                        UiLanguage::Pl => {
                            format!(
                                "Wtyczka „{ext_name}” wymaga zatwierdzenia przed uruchomieniem."
                            )
                        }
                        UiLanguage::De => {
                            format!("Plugin „{ext_name}“ muss vor der Ausführung genehmigt werden.")
                        }
                        UiLanguage::En => {
                            format!("Plugin \"{ext_name}\" requires approval before running.")
                        }
                    });
                }
                ExtensionApproval::Blocked(err) => return refused(err),
            };
            let (wp, bytes, hash) = match approved.into_verified_wasm() {
                Ok(verified) => verified,
                Err(message) => return refused(message),
            };
            let display_name = wp.title.clone();
            let plugin = WasmPlugin::new(format!("wasm:{rel_path}"), bytes)
                .permissions(wp.permissions)
                .named(wp.title);
            return self.run_wasm_command(
                CommandPlugin { plugin, hash },
                &display_name,
                command_id,
                context,
                started,
                answered,
            );
        }

        let list = self.extensions_list_result();
        let ext = list
            .extensions
            .into_iter()
            .find(|e| e.id == extension_id || e.id == wanted)
            .ok_or_else(|| RpcError::not_found(format!("Extension not found: {extension_id}")))?;

        if !ext.enabled {
            return refused(match lang {
                UiLanguage::Pl => format!("Rozszerzenie {} jest wyłączone", ext.name),
                UiLanguage::En => format!("Extension {} is disabled", ext.name),
                UiLanguage::De => format!("Erweiterung {} ist deaktiviert", ext.name),
            });
        }
        let plugin = if ext.built_in {
            builtin_command_plugin(&ext.id, &ext.name)
        } else {
            None
        };
        let Some(plugin) = plugin else {
            return refused(match lang {
                UiLanguage::Pl => format!(
                    "„{}” to kod Luau: działa w aplikacji na komputer i Androida, nie tutaj.",
                    ext.name
                ),
                UiLanguage::De => format!(
                    "„{}“ ist Luau-Code: Er läuft in der Desktop- und Android-App, nicht hier.",
                    ext.name
                ),
                UiLanguage::En => format!(
                    "“{}” is Luau code: it runs in the desktop and Android apps, not here.",
                    ext.name
                ),
            });
        };
        let plugin = match plugin {
            Ok(plugin) => plugin,
            Err(message) => return refused(message),
        };
        self.run_wasm_command(plugin, &ext.name, command_id, context, started, answered)
    }

    /// Executes a command of a WASM extension inside `wasmi`, identically on native hosts
    /// (`StdFs`) and in the browser (`MemFs`). What it writes reaches the notebook once it has
    /// ended, not before.
    fn run_wasm_command(
        &mut self,
        command_plugin: CommandPlugin,
        ext_name: &str,
        command_id: &str,
        context: &crate::ext_command::CommandContext,
        started: jiff::civil::DateTime,
        answered: Vec<crate::ext_command::AnsweredQuestion>,
    ) -> Result<ExtensionsRunCommandResult, RpcError> {
        let failed = |message: String| {
            Ok(ExtensionsRunCommandResult {
                ok: false,
                message,
                question: None,
            })
        };
        let lang_code = ui_language_tag(self.settings.language);
        let vault_root = self
            .open
            .as_ref()
            .map(|o| o.vault.root_path().to_string())
            .ok_or_else(RpcError::vault_not_open)?;
        let CommandPlugin { plugin, hash } = command_plugin;
        // The plugin's host writes the open notebook's own history and store.
        let state_dir = self.device_state_dir().unwrap_or_default().to_string();
        let compiled = match self
            .ext_runtime
            .compile_or_cached(&plugin.id, &hash, &plugin.bytes)
        {
            Ok(m) => m,
            Err(err) => return failed(err),
        };

        let mut host_vault = Vault::new(
            &vault_root,
            &state_dir,
            Arc::clone(&self.fs),
            Arc::new(HostVaultClock {
                clock: Arc::clone(&self.clock),
                time_zone: self.time_zone.clone(),
            }),
        );
        host_vault.open().map_err(RpcError::io)?;
        let host_index = build_index(&mut host_vault);
        let options = HostOptions {
            now: Some(Rc::new(move || started)),
            language: lang_code.to_string(),
            ui_language: lang_code.to_string(),
            dry_run: true,
            update_index: true,
            ..HostOptions::default()
        };
        let host = Rc::new(RefCell::new(NotebookHost::new(
            Rc::new(RefCell::new(host_vault)),
            Rc::new(RefCell::new(host_index)),
            options,
        )));
        let logs: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        {
            let logs = logs.clone();
            host.borrow_mut().on_log = Some(Box::new(move |_, msg| {
                logs.borrow_mut().push(msg.to_string());
            }));
        }

        let engine = WasmEngine::new();
        engine
            .start_with_engine(
                self.ext_runtime.wasmi_engine().clone(),
                host.clone(),
                WasmLimits::default(),
            )
            .map_err(|e| RpcError::internal(format!("WASM engine failed: {e}")))?;
        let loaded = engine.load_compiled(&plugin, compiled);
        if !loaded.ok() {
            return failed(loaded.error);
        }

        // `ctx.block`: the block on that line of the page as the notebook has it now.
        let block = context
            .block_at
            .as_ref()
            .map(|(path, line)| host.borrow().block_at(path, *line))
            .unwrap_or_default();
        let ctx = context.to_ctx(block);
        let res = match crate::ext_command::run_answering(
            &engine, &plugin.id, command_id, &ctx, &answered,
        ) {
            crate::ext_command::CommandRun::Ended(res) => res,
            crate::ext_command::CommandRun::Changed => {
                return failed(match self.settings.language {
                    UiLanguage::Pl => {
                        "Notatnik zmienił się w trakcie polecenia. Uruchom je jeszcze raz; nic \
                         nie zapisano."
                            .to_owned()
                    }
                    UiLanguage::De => {
                        "Das Notizbuch hat sich während des Befehls geändert. Führe ihn erneut \
                         aus; nichts wurde gespeichert."
                            .to_owned()
                    }
                    UiLanguage::En => "The notebook changed while the command ran. Run it again; \
                                       nothing was saved."
                        .to_owned(),
                });
            }
            crate::ext_command::CommandRun::Asks(question) => {
                self.ext_question_serial = self.ext_question_serial.saturating_add(1);
                let waiting = crate::ext_command::pending(
                    crate::ext_command::Asker::Plugin,
                    self.ext_question_serial,
                    &vault_root,
                    &plugin.id,
                    command_id,
                    context,
                    started,
                    answered,
                    question,
                );
                let question = crate::ext_command::question_dto(&waiting, ext_name);
                self.ext_waiting_command = Some(waiting);
                return Ok(ExtensionsRunCommandResult {
                    ok: true,
                    message: String::new(),
                    question: Some(question),
                });
            }
        };
        if !res.ok() {
            return failed(if res.error.is_empty() {
                format!("Command '{command_id}' failed ({})", res.status.name())
            } else {
                res.error
            });
        }

        let writes = host.borrow().dry_writes().to_vec();
        let mut mutated = false;
        if !writes.is_empty()
            && let Some(open) = self.open.as_mut()
        {
            for w in &writes {
                if open.vault.write_text(&w.path, &w.after, ChangeSource::User) {
                    mutated = true;
                }
            }
            if mutated {
                open.sync_events();
            }
        }
        if mutated {
            self.emit(ShellEvent::VaultChanged {
                vault_path: vault_root,
                reason: VaultChangeReason::Pages,
            });
        }

        let printed = logs.borrow().join(" · ");
        let message = crate::ext_command::result_message(&res.value).unwrap_or_else(|| {
            if !printed.is_empty() {
                return printed;
            }
            match self.settings.language {
                UiLanguage::Pl => format!("Uruchomiono „{command_id}” ({ext_name})"),
                UiLanguage::En => format!("Executed \"{command_id}\" ({ext_name})"),
                UiLanguage::De => format!("„{command_id}“ ({ext_name}) ausgeführt"),
            }
        });
        let toast_id = self.next_id("toast");
        self.emit(ShellEvent::Toast {
            id: toast_id,
            message: message.clone(),
            tone: Some(ToastTone::Success),
            action_label: None,
            action_command_id: None,
        });
        Ok(ExtensionsRunCommandResult {
            ok: true,
            message,
            question: None,
        })
    }

    fn backups_list(&self) -> BackupsListResult {
        match &self.open {
            Some(open) => {
                let folder = effective_backups_folder(&open.vault, self.backups_folder.as_deref());
                list_vault_backups(self.fs.as_ref(), &open.vault, &folder, &open.name)
            }
            None => BackupsListResult {
                enabled: false,
                folder: self.backups_folder.clone().unwrap_or_default(),
                keep: brulion_backup::DEFAULT_KEEP,
                interval: BackupIntervalKind::Off,
                skip_if_unchanged: true,
                last_backup_at: None,
                backups: Vec::new(),
            },
        }
    }

    fn backups_create(&mut self) -> Result<BackupsCreateResult, RpcError> {
        let now_local = self.clock.now_local();
        let now_utc_ms = self.clock.now_utc_ms();
        let tz = self.time_zone.clone();
        let language = self.settings.language;
        let backups_folder = self.backups_folder.clone();
        let fs = Arc::clone(&self.fs);

        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let folder = effective_backups_folder(&open.vault, backups_folder.as_deref());
        let vault_name = open.name.clone();
        let result = create_vault_backup(
            fs.as_ref(),
            &mut open.vault,
            BackupCreateContext {
                folder: &folder,
                vault_name: &vault_name,
                now_local,
                now_utc_ms,
                tz: &tz,
                language,
            },
        )?;
        let toast_id = self.next_id("toast");
        self.emit(ShellEvent::Toast {
            id: toast_id,
            message: result.message.clone(),
            tone: Some(if result.created {
                ToastTone::Success
            } else {
                ToastTone::Warning
            }),
            action_label: None,
            action_command_id: None,
        });
        if result.created {
            let notif_id = self.next_id("notif-backup");
            let title = match self.settings.language {
                UiLanguage::Pl => "Utworzono kopię zapasową".to_string(),
                UiLanguage::En => "Backup completed".to_string(),
                UiLanguage::De => "Backup abgeschlossen".to_string(),
            };
            self.push_runtime_notification(NotificationItem {
                id: notif_id,
                kind: NotificationKind::Backup,
                title,
                body: result.message.clone(),
                timestamp: clock_time(now_local.time()),
                read: false,
                target: Some(NavigateTarget::destination(DestinationKind::Settings)),
            });
        }
        Ok(result)
    }

    fn backups_run_scheduled(&mut self) -> Result<BackupsRunScheduledResult, RpcError> {
        let now_local = self.clock.now_local();
        let now_utc_ms = self.clock.now_utc_ms();
        let tz = self.time_zone.clone();
        let language = self.settings.language;
        let backups_folder = self.backups_folder.clone();
        let fs = Arc::clone(&self.fs);

        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let folder = effective_backups_folder(&open.vault, backups_folder.as_deref());
        let vault_name = open.name.clone();
        let result = run_scheduled_vault_backup(
            fs.as_ref(),
            &mut open.vault,
            BackupCreateContext {
                folder: &folder,
                vault_name: &vault_name,
                now_local,
                now_utc_ms,
                tz: &tz,
                language,
            },
        )?;
        if result.created {
            let notif_id = self.next_id("notif-backup");
            let title = match self.settings.language {
                UiLanguage::Pl => "Automatyczna kopia zapasowa".to_string(),
                UiLanguage::En => "Scheduled backup completed".to_string(),
                UiLanguage::De => "Geplantes Backup abgeschlossen".to_string(),
            };
            self.push_runtime_notification(NotificationItem {
                id: notif_id,
                kind: NotificationKind::Backup,
                title,
                body: result.message.clone(),
                timestamp: clock_time(now_local.time()),
                read: false,
                target: Some(NavigateTarget::destination(DestinationKind::Settings)),
            });
        }
        Ok(result)
    }

    fn conflicts_resolve(
        &mut self,
        params: &ConflictsResolveParams,
    ) -> Result<ConflictsResolveResult, RpcError> {
        let now_ms = self.clock.now_utc_ms();
        let tz = self.time_zone.clone();
        let (result, vault_path) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let res = resolve_conflict(
                &mut open.vault,
                &mut open.index,
                &mut self.sessions,
                params,
                now_ms,
                &tz,
            )?;
            if res.resolved {
                open.stats_cache.mark_reconcile();
            }
            (res, open.vault.root_path().to_string())
        };

        // A decision on an agents' thread's copy: the threads follow the thread's file (the
        // vault's own settings follow `.brulion/config.json` by themselves).
        if result.resolved
            && let Some(original) =
                conflict_original(&params.conflict_id).filter(|path| is_chat_data_file(path))
        {
            let decided = !matches!(params.choice, ConflictResolutionChoice::Local);
            self.reload_agent_threads(decided.then_some(original.as_str()));
        }

        if result.resolved {
            self.refresh_conflict_count();
            let status = self.sync_status.clone();
            self.emit(ShellEvent::VaultChanged {
                vault_path,
                reason: VaultChangeReason::Pages,
            });
            self.emit(ShellEvent::SyncStatus { status });

            let message = match (params.choice, self.settings.language) {
                (ConflictResolutionChoice::Local, UiLanguage::Pl) => "Zachowano wersję lokalną",
                (ConflictResolutionChoice::Local, UiLanguage::En) => "Kept local version",
                (ConflictResolutionChoice::Local, UiLanguage::De) => "Lokale Version behalten",
                (ConflictResolutionChoice::Remote, UiLanguage::Pl) => "Zachowano wersję zdalną",
                (ConflictResolutionChoice::Remote, UiLanguage::En) => "Kept remote version",
                (ConflictResolutionChoice::Remote, UiLanguage::De) => "Entfernte Version behalten",
                (ConflictResolutionChoice::Both, UiLanguage::Pl) => "Zachowano obie wersje",
                (ConflictResolutionChoice::Both, UiLanguage::En) => "Kept both versions",
                (ConflictResolutionChoice::Both, UiLanguage::De) => "Beide Versionen behalten",
                (ConflictResolutionChoice::Merged, UiLanguage::Pl) => "Zapisano scalony plik",
                (ConflictResolutionChoice::Merged, UiLanguage::En) => "Saved merged file",
                (ConflictResolutionChoice::Merged, UiLanguage::De) => {
                    "Zusammengeführte Datei gespeichert"
                }
            }
            .to_string();
            let toast_id = self.next_id("toast");
            self.emit(ShellEvent::Toast {
                id: toast_id,
                message,
                tone: Some(ToastTone::Success),
                action_label: None,
                action_command_id: None,
            });
        }

        Ok(result)
    }

    fn lock_status(&mut self) -> LockStatus {
        let encrypted_vault = self
            .open
            .as_ref()
            .is_some_and(|o| detect_encrypted_vault(self.fs.as_ref(), &o.vault, &o.index));
        self.security
            .lock_status(self.moment(), encrypted_vault, self.settings.language)
    }

    fn lock_now(&mut self) -> LockLockResult {
        let held = self.security.windows_hold_secrets();
        let locked = self.security.lock_now();
        self.encrypted_notes_locked(held, false);
        self.drop_texts_behind_lock();
        LockLockResult { locked }
    }

    /// What no locked app keeps readable in memory: the pages of encrypted notes, the notes'
    /// texts for an undo of the last replace, and cached spellcheck words/suggestions.
    fn drop_texts_behind_lock(&mut self) {
        self.drop_encrypted_sessions();
        self.replace_undo = None;
        self.spell.on_secrets_locked();
    }

    fn lock_unlock(&mut self, params: &LockUnlockParams) -> LockUnlockResult {
        let wall_now = self.wall_now();
        let mono_now = self.mono_now();
        let language = self.settings.language;
        let state_dir = self.device_state_dir().map(str::to_string);
        let persist_ctx = state_dir.as_deref().map(|dir| (self.fs.as_ref(), dir));
        if params.biometric_verified {
            // Only honor OS biometric verification on mobile platforms that bridge native
            // BiometricPrompt / FaceID hardware AND when `settings.biometric_unlock` is enabled.
            // Desktop/web callers cannot bypass the PIN by asserting `biometricVerified: true`.
            let platform_supports_biometric =
                matches!(self.platform, PlatformKind::Android | PlatformKind::Ios);
            let biometric_allowed = self.settings.biometric_unlock && platform_supports_biometric;
            return self.security.unlock_biometric(
                biometric_allowed,
                wall_now,
                mono_now,
                language,
                persist_ctx,
            );
        }
        self.security.unlock(
            &params.passphrase,
            wall_now,
            mono_now,
            language,
            persist_ctx,
        )
    }

    fn lock_configure(&mut self, params: &LockConfigureParams) -> Result<LockStatus, RpcError> {
        let wall_now = self.wall_now();
        let mono_now = self.mono_now();
        let language = self.settings.language;
        let state_dir = self.device_state_dir().map(str::to_string);
        let persist_ctx = state_dir.as_deref().map(|dir| (self.fs.as_ref(), dir));
        self.security
            .configure(params, wall_now, mono_now, language, persist_ctx)?;
        Ok(self.lock_status())
    }

    fn lock_activity(&mut self, params: &LockActivityParams) -> LockStatus {
        let mono_now = self.mono_now();
        // First what was used, then whose time is over (`dispatch_rpc` leaves it to this).
        if let Some(ms_ago) = params.encrypted_notes_idle_ms {
            let now = self.moment();
            self.security.secrets_used_ago(ms_ago, now);
        }
        self.expire_secrets();
        let held = self.security.windows_hold_secrets();
        if self.security.handle_activity(params.event, mono_now) {
            self.encrypted_notes_locked(held, false);
            self.drop_texts_behind_lock();
        }
        self.lock_status()
    }

    // ---- Wave 8: Encrypted Notes (`.mdenc`) & Inline Meld Encrypt (`%%🔐...🔐%%`) ---------------

    fn encryption_status(&mut self, raw_page_id: &str) -> Result<EncryptionStatusResult, RpcError> {
        let norm = normalize_page_id(raw_page_id)?;
        let moment = self.moment();

        // A journal day without a note answers too: nothing in it is encrypted yet.
        let (now, locale) = self.now_and_locale();
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        if !open.vault.exists(&norm)
            && self
                .unwritten
                .start_text(&mut open.vault, &norm, &now, locale)
                .is_none()
        {
            return Err(RpcError::not_found(format!("Page not found: {norm}")));
        }

        if is_encrypted_note_path(&norm) {
            if let Some((decrypted, hint)) = self.resolve_unlocked_encrypted_note(&norm)? {
                let inline_spans = self
                    .security
                    .collect_inline_spans(&norm, &decrypted, moment);
                return Ok(EncryptionStatusResult {
                    page_id: norm.clone(),
                    path: norm,
                    is_encrypted_note: true,
                    is_unlocked: true,
                    hint,
                    inline_spans,
                    keyring_count: self.security.keyring_len(),
                });
            }
            let raw = self
                .open
                .as_mut()
                .ok_or_else(RpcError::vault_not_open)?
                .vault
                .read_text(&norm)
                .unwrap_or_default();
            return Ok(EncryptionStatusResult {
                page_id: norm.clone(),
                path: norm,
                is_encrypted_note: true,
                is_unlocked: false,
                hint: read_encrypted_note_hint(&raw),
                inline_spans: Vec::new(),
                keyring_count: self.security.keyring_len(),
            });
        }

        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let content = self
            .unwritten
            .read_or_start(&mut open.vault, &norm, &now, locale)
            .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?
            .text;
        let inline_spans = self.security.collect_inline_spans(&norm, &content, moment);
        Ok(EncryptionStatusResult {
            page_id: norm.clone(),
            path: norm,
            is_encrypted_note: false,
            is_unlocked: false,
            hint: String::new(),
            inline_spans,
            keyring_count: self.security.keyring_len(),
        })
    }

    fn encryption_unlock_note(
        &mut self,
        params: &EncryptionUnlockNoteParams,
    ) -> Result<EncryptionUnlockNoteResult, RpcError> {
        let norm = normalize_page_id(&params.page_id)?;
        if !is_encrypted_note_path(&norm) {
            return Err(RpcError::invalid_params(format!(
                "Page is not an encrypted .mdenc note: {norm}"
            )));
        }
        let read = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            open.vault
                .read_binary(&norm)
                .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?
        };
        let raw = brulion_vault::util::decode_utf8(&read);
        let pw = SecureBytes::from_utf8(&params.password);
        let opened = meld::open_note(&raw, &pw, None);
        if let Some(failure) = opened.failure {
            return Ok(EncryptionUnlockNoteResult {
                ok: false,
                page: None,
                error: Some(localized_encryption_failure(
                    failure,
                    self.settings.language,
                )),
                keyring_count: self.security.keyring_len(),
            });
        }

        let now = self.moment();
        let decrypted = opened.text.to_string();
        let hint = opened.hint.clone();
        self.security.remember_password(&norm, &pw, now);
        self.security.store_unlocked_note(
            &norm,
            UnlockedNoteEntry {
                key: opened.key,
                hint: opened.hint,
                read,
            },
        );

        let ctx = self.view_context();
        let detail = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let session = self
                .sessions
                .entry(norm.clone())
                .or_insert_with(|| PageEditorSession::from_source(&decrypted));
            session.sync_from_source(&decrypted);
            build_unlocked_encrypted_page_detail(
                &mut open.vault,
                session,
                &norm,
                &decrypted,
                &hint,
                &open.favorites,
                &ctx,
            )
        };

        Ok(EncryptionUnlockNoteResult {
            ok: true,
            page: Some(detail),
            error: None,
            keyring_count: self.security.keyring_len(),
        })
    }

    fn encryption_lock_note(
        &mut self,
        params: &EncryptionLockNoteParams,
    ) -> Result<EncryptionLockNoteResult, RpcError> {
        let target = params
            .page_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let Some(raw_id) = target {
            let norm = normalize_page_id(raw_id)?;
            self.security.lock_page(&norm);
            if is_encrypted_note_path(&norm) {
                self.sessions.remove(&norm);
            }
            self.forget_vim_text();
            self.spell.on_secrets_locked();
            self.emit(ShellEvent::EncryptionLocked {
                page_id: Some(norm),
                time_over: false,
                by_hand: true,
            });
        } else {
            let held = self.security.windows_hold_for_a_lock_by_hand();
            self.security.clear_session_secrets();
            self.encrypted_notes_locked(held, true);
        }
        Ok(EncryptionLockNoteResult {
            ok: true,
            keyring_count: self.security.keyring_len(),
        })
    }

    fn encryption_encrypt_note(
        &mut self,
        params: &EncryptionEncryptNoteParams,
    ) -> Result<EncryptionNoteTransformResult, RpcError> {
        let norm = normalize_page_id(&params.page_id)?;
        if params.password.is_empty() {
            return Err(RpcError::invalid_params(
                "Encryption password cannot be empty",
            ));
        }
        if is_encrypted_note_path(&norm) {
            return Err(RpcError::invalid_params(format!(
                "Note is already encrypted: {norm}"
            )));
        }

        let hint = params.hint.as_deref().unwrap_or("").trim().to_string();
        let (plaintext, target_path) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            // The bytes themselves: `read_text` turns a broken character into U+FFFD, and the
            // original file and its history are deleted below, so a page that is not UTF-8
            // (e.g. saved in Windows-1250) would be lost for good. Refuse it before anything
            // is written or removed.
            let bytes = open
                .vault
                .read_binary(&norm)
                .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?;
            if std::str::from_utf8(&bytes).is_err() {
                return Err(RpcError::invalid_params(format!(
                    "Cannot encrypt {norm}: the file is not valid UTF-8 text"
                )));
            }
            let content = brulion_vault::util::decode_utf8(&bytes);
            let stem = paths::strip_markdown_extension(&norm);
            let desired = format!("{stem}.{ENCRYPTED_NOTE_EXTENSION}");
            let unique = paths::unique_path(&desired, |cand| open.vault.exists(cand));
            (content, unique)
        };

        let pw = SecureBytes::from_utf8(&params.password);
        let note_key = meld::derive_note_key(&pw, None, meld::DEFAULT_ITERATIONS);
        let encrypted_json = meld::write_note_file_with_key(&plaintext, &note_key, &hint, None)
            .ok_or_else(|| RpcError::internal("Failed to encrypt note"))?;

        let ctx = self.view_context();
        let language = self.settings.language;
        let fs = Arc::clone(&self.fs);
        let (vault_path, detail) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            with_newest(|| {
                keep_habit_days_of(fs.as_ref(), &mut open.vault, &open.index, &norm, language)
            })?;
            if !open
                .vault
                .write_text(&target_path, &encrypted_json, ChangeSource::User)
            {
                return Err(RpcError::io(open.vault.error_string().to_string()));
            }
            if !open.vault.remove_permanently(&norm, ChangeSource::User) {
                return Err(RpcError::io(open.vault.error_string().to_string()));
            }
            open.sync_events();
            purge_plaintext_traces(&mut open.vault, &norm, &target_path, &self.time_zone);
            open.sync_events();
            if open.favorites.remove(&norm) {
                save_favorite(&mut open.vault, &norm, false);
                save_favorite(&mut open.vault, &target_path, true);
                open.favorites.insert(target_path.clone());
            }
            self.sessions.remove(&norm);
            let session = self
                .sessions
                .entry(target_path.clone())
                .or_insert_with(|| PageEditorSession::from_source(&plaintext));
            session.sync_from_source(&plaintext);
            let detail = build_unlocked_encrypted_page_detail(
                &mut open.vault,
                session,
                &target_path,
                &plaintext,
                &hint,
                &open.favorites,
                &ctx,
            );
            (open.vault.root_path().to_string(), detail)
        };

        let now = self.moment();
        self.security.lock_page(&norm);
        self.security.remember_password(&target_path, &pw, now);
        self.security.store_unlocked_note(
            &target_path,
            UnlockedNoteEntry {
                key: note_key,
                hint,
                read: encrypted_json.into_bytes(),
            },
        );
        self.retarget_tabs(&norm, &target_path, &detail.title);
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });

        Ok(EncryptionNoteTransformResult {
            ok: true,
            page_id: target_path.clone(),
            path: target_path,
            page: Some(detail),
            error: None,
        })
    }

    fn encryption_decrypt_note_permanently(
        &mut self,
        params: &EncryptionDecryptNoteParams,
    ) -> Result<EncryptionNoteTransformResult, RpcError> {
        let norm = normalize_page_id(&params.page_id)?;
        if !is_encrypted_note_path(&norm) {
            return Err(RpcError::invalid_params(format!(
                "Note is not an encrypted .mdenc note: {norm}"
            )));
        }

        let (raw, target_path) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let raw = open
                .vault
                .read_text(&norm)
                .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?;
            let stem = strip_encrypted_extension(&norm);
            let desired = format!("{stem}.md");
            let unique = paths::unique_path(&desired, |cand| open.vault.exists(cand));
            (raw, unique)
        };

        let pw = SecureBytes::from_utf8(&params.password);
        let decrypted = match meld::decrypt_note(&raw, &pw) {
            Ok(plain) => plain,
            Err(failure) => {
                return Ok(EncryptionNoteTransformResult {
                    ok: false,
                    page_id: norm.clone(),
                    path: norm,
                    page: None,
                    error: Some(localized_encryption_failure(
                        failure,
                        self.settings.language,
                    )),
                });
            }
        };

        let ctx = self.view_context();
        let planning_ctx = self.planning_context();
        let fs = Arc::clone(&self.fs);
        let decrypted_text = decrypted.as_str();
        let (vault_path, detail, modified_habit_notes) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let dialect = dialect_config(open.vault.config());
            let cleared_day_and_ids = journal_date_from_path(&target_path, &dialect).map(|day| {
                let day_iso = iso_date(day);
                let ids = cleared_habit_ids_for_day(fs.as_ref(), open.vault.root_path(), &day_iso);
                (day_iso, ids)
            });
            if !open
                .vault
                .write_text(&target_path, decrypted_text, ChangeSource::User)
            {
                return Err(RpcError::io(open.vault.error_string().to_string()));
            }
            if !open.vault.remove_permanently(&norm, ChangeSource::User) {
                return Err(RpcError::io(open.vault.error_string().to_string()));
            }
            open.sync_events();
            let mut modified_habit_notes: Vec<(String, String)> = Vec::new();
            if let Some((day_iso, ids)) = cleared_day_and_ids {
                for habit_id in ids {
                    let log_params = HabitsLogParams {
                        habit_id,
                        date: Some(day_iso.clone()),
                        state: Some(HabitLogState::Clear),
                        value: None,
                    };
                    match with_newest(|| {
                        log_habit(
                            fs.as_ref(),
                            &mut open.vault,
                            &mut open.index,
                            &log_params,
                            planning_ctx.now_local,
                            &planning_ctx.tz,
                            planning_ctx.language,
                        )
                    }) {
                        Ok((_, modified)) => modified_habit_notes.extend(modified),
                        Err(err) if err.code == "not_found" => {}
                        Err(err) => log::warn!(
                            "could not re-apply cleared habit day {day_iso} after decrypting {target_path}: {}",
                            err.message
                        ),
                    }
                }
            }
            let effective_text = if modified_habit_notes.is_empty() {
                decrypted_text.to_string()
            } else {
                open.vault
                    .read_text(&target_path)
                    .unwrap_or_else(|| decrypted_text.to_string())
            };
            if open.favorites.remove(&norm) {
                save_favorite(&mut open.vault, &norm, false);
                save_favorite(&mut open.vault, &target_path, true);
                open.favorites.insert(target_path.clone());
            }
            self.sessions.remove(&norm);
            let session = self
                .sessions
                .entry(target_path.clone())
                .or_insert_with(|| PageEditorSession::from_source(&effective_text));
            session.sync_from_source(&effective_text);
            let detail = build_page_detail(
                &mut open.vault,
                &open.index,
                session,
                &target_path,
                &effective_text,
                &open.favorites,
                &ctx,
            );
            (
                open.vault.root_path().to_string(),
                detail,
                modified_habit_notes,
            )
        };

        if !modified_habit_notes.is_empty() {
            self.follow_habit_check(&modified_habit_notes);
        }
        self.security.lock_page(&norm);
        self.retarget_tabs(&norm, &target_path, &detail.title);
        self.emit(ShellEvent::EncryptionDecrypted { page_id: norm });
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });

        Ok(EncryptionNoteTransformResult {
            ok: true,
            page_id: target_path.clone(),
            path: target_path,
            page: Some(detail),
            error: None,
        })
    }

    fn encryption_encrypt_inline(
        &mut self,
        params: &EncryptionEncryptInlineParams,
    ) -> Result<EncryptionEncryptInlineResult, RpcError> {
        let norm = normalize_page_id(&params.page_id)?;
        if params.text.is_empty() {
            return Err(RpcError::invalid_params("Text to encrypt cannot be empty"));
        }
        if params.password.is_empty() {
            return Err(RpcError::invalid_params(
                "Encryption password cannot be empty",
            ));
        }
        let hint = params.hint.as_deref().unwrap_or("").trim();
        if !is_valid_encrypted_hint(hint) {
            return Err(RpcError::invalid_params(
                "Hint cannot contain 🔐, 💡, or line breaks",
            ));
        }

        let is_enc = is_encrypted_note_path(&norm);
        let content = if is_enc {
            self.resolve_unlocked_encrypted_note(&norm)?
                .ok_or_else(|| self.note_locked(&norm))?
                .0
        } else {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            open.vault
                .read_text(&norm)
                .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?
        };

        let pw = SecureBytes::from_utf8(&params.password);
        let hidden = params.hidden.unwrap_or(true);
        let fragment = fragments::encrypt_fragment(&params.text, &pw, hint, hidden, None)
            .ok_or_else(|| RpcError::invalid_params("Invalid encrypted fragment hint"))?;

        let range = inline_encryption_range(&content, params)?;
        let updated = match range {
            Some((start_byte, end_byte)) => {
                fragments::replace_range(&content, start_byte, end_byte, &fragment)
            }
            None => {
                if content.is_empty() {
                    format!("{fragment}\n")
                } else if content.ends_with('\n') {
                    format!("{content}{fragment}\n")
                } else {
                    format!("{content}\n{fragment}\n")
                }
            }
        };

        let detail = self.write_note_markdown_preserving_encryption(&norm, &updated)?;
        if range.is_some() {
            // The selection was the page's own text: every earlier snapshot of the page (and the
            // one this write just took of the page as it was) may hold it in plain text, so the
            // page's local version history goes, as with a whole note's encryption
            // (docs/SYNC-ENCRYPTION.md, "Encrypting a note: history and comments"). Text appended
            // from the dialog was never on the page, so its history stays.
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            purge_page_history(&open.vault, &norm);
        }
        let now = self.moment();
        self.security.remember_password(&norm, &pw, now);
        if let Some(span) = find_encrypted_fragments(&fragment).into_iter().next()
            && let Some(payload) = fragment.get(span.payload_from..span.payload_to)
        {
            self.security.cache_decrypted_fragment(
                &norm,
                payload,
                Plaintext::new(params.text.clone()),
            );
        }

        Ok(EncryptionEncryptInlineResult {
            ok: true,
            fragment,
            page: detail,
        })
    }

    fn encryption_decrypt_inline(
        &mut self,
        params: &EncryptionDecryptInlineParams,
    ) -> Result<EncryptionDecryptInlineResult, RpcError> {
        let norm = normalize_page_id(&params.page_id)?;
        let now = self.moment();

        let is_enc = is_encrypted_note_path(&norm);
        let content = if is_enc {
            self.resolve_unlocked_encrypted_note(&norm)?
                .ok_or_else(|| {
                    RpcError::new(
                        "note_locked",
                        "Encrypted note must be unlocked before decrypting passages",
                    )
                })?
                .0
        } else {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            open.vault
                .read_text(&norm)
                .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?
        };

        let spans = find_encrypted_fragments(&content);
        let span = spans.get(params.span_index).ok_or_else(|| {
            RpcError::not_found(format!(
                "Encrypted fragment {} not found in '{norm}'",
                params.span_index
            ))
        })?;
        let payload = content
            .get(span.payload_from..span.payload_to)
            .unwrap_or("")
            .to_string();

        let candidates: Vec<SecureBytes> =
            match params.password.as_deref().filter(|p| !p.is_empty()) {
                Some(explicit) => vec![SecureBytes::from_utf8(explicit)],
                None => self.security.candidates(&norm, now),
            };
        if candidates.is_empty() {
            return Ok(EncryptionDecryptInlineResult {
                ok: false,
                plaintext: None,
                page: None,
                error: Some(password_required_message(self.settings.language)),
            });
        }

        let mut last_failure = brulion_encryption::Failure::WrongPassword;
        for pw in candidates {
            match fragments::decrypt_fragment(&content, span, &pw) {
                Ok(plain) => {
                    self.security.remember_password(&norm, &pw, now);
                    if params.permanent == Some(true) {
                        let replaced =
                            fragments::decrypt_in_place(&content, span, &pw).map_err(|f| {
                                RpcError::internal(localized_encryption_failure(
                                    f,
                                    self.settings.language,
                                ))
                            })?;
                        self.security.remove_cached_fragment(&norm, &payload);
                        let detail =
                            self.write_note_markdown_preserving_encryption(&norm, &replaced)?;
                        return Ok(EncryptionDecryptInlineResult {
                            ok: true,
                            plaintext: Some(plain.to_string()),
                            page: Some(detail),
                            error: None,
                        });
                    }
                    let text = plain.to_string();
                    self.security
                        .cache_decrypted_fragment(&norm, &payload, plain);
                    return Ok(EncryptionDecryptInlineResult {
                        ok: true,
                        plaintext: Some(text),
                        page: None,
                        error: None,
                    });
                }
                Err(failure) => {
                    last_failure = failure;
                }
            }
        }

        Ok(EncryptionDecryptInlineResult {
            ok: false,
            plaintext: None,
            page: None,
            error: Some(localized_encryption_failure(
                last_failure,
                self.settings.language,
            )),
        })
    }

    fn stats_summary(
        &mut self,
        params: &StatsSummaryParams,
    ) -> Result<StatsSummaryResult, RpcError> {
        let today = self.clock.now_local().date();
        let override_content = match params
            .page_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(raw) => {
                let norm = normalize_page_id(raw)?;
                if is_encrypted_note_path(&norm) {
                    self.resolve_unlocked_encrypted_note(&norm)?
                        .map(|(plain, _)| plain)
                } else if let Some(open) = self.open.as_mut() {
                    // A journal day without a note is counted as what it starts with.
                    let (now, locale) = (
                        Now::new(self.clock.now_local(), self.time_zone.clone()),
                        self.settings.language.to_dates_locale(),
                    );
                    self.unwritten
                        .start_text(&mut open.vault, &norm, &now, locale)
                } else {
                    None
                }
            }
            None => None,
        };
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        build_stats_summary(
            &mut open.vault,
            &open.index,
            &mut open.stats_cache,
            params,
            today,
            override_content.as_deref(),
            &mut self.stats_markdown_count_calls,
        )
    }

    fn page_qr(&mut self, params: &PageQrParams) -> Result<PageQrResult, RpcError> {
        let norm = normalize_page_id(&params.page_id)?;
        let tz = self.time_zone.clone();
        if is_encrypted_note_path(&norm) {
            let (decrypted, _) = self
                .resolve_unlocked_encrypted_note(&norm)?
                .ok_or_else(|| {
                    RpcError::new(
                        "note_locked",
                        "Unlock the encrypted note before sharing via QR",
                    )
                })?;
            let config = self
                .open
                .as_ref()
                .map(|o| o.vault.config().clone())
                .unwrap_or_default();
            return crate::io_bridge::build_page_qr_for_content_with_options(
                &norm,
                &note_display_title(&norm),
                &decrypted,
                &config,
                &tz,
                params,
            );
        }
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        crate::io_bridge::build_page_qr_with_options(&mut open.vault, &tz, params)
    }

    fn write_note_markdown_preserving_encryption(
        &mut self,
        norm: &str,
        markdown: &str,
    ) -> Result<PageDetail, RpcError> {
        let ctx = self.view_context();
        if is_encrypted_note_path(norm) {
            let hint = self.encrypt_and_write_unlocked_note(norm, markdown)?;
            let (vault_path, detail) = {
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let session = self
                    .sessions
                    .entry(norm.to_string())
                    .or_insert_with(|| PageEditorSession::from_source(markdown));
                session.sync_from_source(markdown);
                let detail = build_unlocked_encrypted_page_detail(
                    &mut open.vault,
                    session,
                    norm,
                    markdown,
                    &hint,
                    &open.favorites,
                    &ctx,
                );
                (open.vault.root_path().to_string(), detail)
            };
            self.emit(ShellEvent::VaultChanged {
                vault_path,
                reason: VaultChangeReason::Pages,
            });
            return Ok(detail);
        }

        let (vault_path, is_journal, detail) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let dialect = dialect_config(open.vault.config());
            let is_journal = journal_date_from_path(norm, &dialect).is_some();
            open.vault.set_history_reason("edit");
            let wrote = open.vault.write_text(norm, markdown, ChangeSource::User);
            open.vault.set_history_reason("");
            if !wrote {
                return Err(RpcError::io(open.vault.error_string().to_string()));
            }
            open.sync_events();
            let session = self
                .sessions
                .entry(norm.to_string())
                .or_insert_with(|| PageEditorSession::from_source(markdown));
            session.sync_from_source(markdown);
            let detail = build_page_detail(
                &mut open.vault,
                &open.index,
                session,
                norm,
                markdown,
                &open.favorites,
                &ctx,
            );
            (open.vault.root_path().to_string(), is_journal, detail)
        };
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: if is_journal {
                VaultChangeReason::Journal
            } else {
                VaultChangeReason::Pages
            },
        });
        Ok(detail)
    }

    /// The open notebook with what a change of its notes needs (`crate::open_notes`).
    fn open_notes(&mut self) -> Result<OpenNotes<'_>, RpcError> {
        let now = self.moment();
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        Ok(OpenNotes {
            vault: &mut open.vault,
            index: &mut open.index,
            stats_cache: &mut open.stats_cache,
            threads_changed: &mut open.threads_changed,
            sessions: &mut self.sessions,
            security: &mut self.security,
            now,
            language: self.settings.language,
            warning: None,
        })
    }

    /// Tells the windows of [`OpenNotes::warning`], once the change is done.
    fn warn(&mut self, warning: Option<String>) {
        let Some(message) = warning else {
            return;
        };
        self.emit(ShellEvent::Toast {
            id: "encrypted-day-reminder".to_owned(),
            message,
            tone: Some(ToastTone::Warning),
            action_label: None,
            action_command_id: None,
        });
    }

    fn resolve_unlocked_encrypted_note(
        &mut self,
        norm: &str,
    ) -> Result<Option<(String, String)>, RpcError> {
        self.open_notes()?.unlocked_text(norm)
    }

    fn unlocked_flashcard_overlays(&mut self) -> Result<Vec<(String, String)>, RpcError> {
        let Some(open) = self.open.as_ref() else {
            return Err(RpcError::vault_not_open());
        };
        let enc_paths: Vec<String> = open
            .vault
            .markdown_files()
            .into_iter()
            .filter(|f| {
                is_encrypted_note_path(&f.path) && self.security.unlocked_note(&f.path).is_some()
            })
            .map(|f| f.path)
            .collect();
        let mut out = Vec::with_capacity(enc_paths.len());
        for path in enc_paths {
            if let Some((plaintext, _)) = self.resolve_unlocked_encrypted_note(&path)? {
                out.push((path, plaintext));
            }
        }
        Ok(out)
    }

    fn encrypted_text_to_change(&mut self, norm: &str) -> Result<String, RpcError> {
        self.open_notes()?.encrypted_text_to_change(norm)
    }

    /// Refuses a text for the whole note that does not say what it was made of, once the note's
    /// time is over: a window has the empty page of a locked note by then, and a text made of that
    /// one (a dictation, a template) would replace all the note holds.
    fn refuse_whole_text_when_locked(&self, norm: &str) -> Result<(), RpcError> {
        match self.security.unlocked_note(norm) {
            Some(_) => Ok(()),
            None => Err(self.note_locked(norm)),
        }
    }

    fn encrypt_and_write_unlocked_note(
        &mut self,
        norm: &str,
        markdown: &str,
    ) -> Result<String, RpcError> {
        self.open_notes()?.write_encrypted(norm, markdown)
    }

    fn mono_now(&self) -> i64 {
        i64::try_from(self.clock.monotonic_ms()).unwrap_or(i64::MAX)
    }

    fn wall_now(&self) -> i64 {
        self.clock.now_utc_ms()
    }

    fn moment(&self) -> Moment {
        Moment {
            mono: self.mono_now(),
            wall: self.wall_now(),
        }
    }

    /// Locks the encrypted notes whose time is over and says so (`encryption.locked`). Their
    /// editor sessions stay for the last saves, whose blocks are named by them, and go with the
    /// keys kept for those. Returns whether it locked them now.
    fn expire_secrets(&mut self) -> bool {
        let now = self.moment();
        match self.security.expire_secrets(now) {
            Expired::Nothing => false,
            Expired::Locked => {
                self.encrypted_notes_time_over();
                true
            }
            Expired::Closed(paths) => {
                for path in paths {
                    self.sessions.remove(&path);
                }
                // What a key without a page brought since the lock. (With a note open again, the
                // text goes with the next lock.)
                if !self.security.holds_secrets() {
                    self.forget_vim_text();
                }
                false
            }
        }
    }

    /// Clears Vim text state after a lock, including any active Ex/search command line that
    /// `brulion_vim::Engine::forget_text` leaves behind.
    fn forget_vim_text(&mut self) {
        self.vim_session.forget_text();
        if self.vim_holds_encrypted_text && self.vim_command_line_active {
            self.vim_session.reset(&VimResetParams { mode: None });
            self.vim_command_line_active = false;
        }
        self.vim_holds_encrypted_text = false;
    }

    /// Whether a key brought Vim the text of an encrypted note that is locked: a window sends the
    /// text it still shows, and that key may be what finds the time over (`notes_just_locked`). No
    /// later lock would take the text out again.
    fn is_key_of_locked_note(&self, params: &VimFeedParams, notes_just_locked: bool) -> bool {
        match params.page_id.as_deref() {
            Some(page) => {
                is_encrypted_note_path(page)
                    && normalize_page_id(page)
                        .is_ok_and(|norm| self.security.unlocked_note(&norm).is_none())
            }
            // Nothing says whose text it is. Later ones may be somebody typing in another note.
            None => notes_just_locked,
        }
    }

    /// The answer to a changed property of an encrypted note: none of them when the change came
    /// after its time was over.
    fn encrypted_note_properties(
        &self,
        norm: &str,
        properties: Vec<crate::protocol::PageProperty>,
    ) -> PagePropertiesResult {
        let locked = self.security.unlocked_note(norm).is_none();
        PagePropertiesResult {
            properties: if locked { Vec::new() } else { properties },
            locked,
        }
    }

    /// A refused save tells the text the note has now, for the two to be joined; but not that of
    /// a locked note, into which a save on its way still comes for a moment.
    fn without_locked_text(&self, err: RpcError) -> RpcError {
        let locked = err.conflict.as_ref().and_then(|conflict| {
            normalize_page_id(&conflict.page_id).ok().filter(|norm| {
                is_encrypted_note_path(norm) && self.security.unlocked_note(norm).is_none()
            })
        });
        match locked {
            Some(norm) => self.note_locked(&norm),
            None => err,
        }
    }

    fn note_locked(&self, norm: &str) -> RpcError {
        note_locked_error(&note_display_title(norm), self.settings.language)
    }

    /// Every encrypted note was just locked; the windows are told when they had something to drop
    /// (`held`, `SecurityState::windows_hold_secrets` before the lock).
    fn encrypted_notes_locked(&mut self, held: bool, by_hand: bool) {
        self.drop_encrypted_sessions();
        self.spell.on_secrets_locked();
        self.forget_vim_text();
        if held {
            self.security.windows_told_of_lock(by_hand);
            self.emit(ShellEvent::EncryptionLocked {
                page_id: None,
                time_over: false,
                by_hand,
            });
        }
    }

    /// Another notebook was opened, or this one closed: its open notes went with it, and every
    /// window drops what it keeps of them. (The same notebook opened again keeps them open.)
    fn notebook_secrets_gone(&mut self, held: bool) {
        if held && !self.security.windows_hold_secrets() {
            self.encrypted_notes_locked(true, false);
        }
    }

    fn encrypted_notes_time_over(&mut self) {
        self.forget_vim_text();
        self.spell.on_secrets_locked();
        self.emit(ShellEvent::EncryptionLocked {
            page_id: None,
            time_over: true,
            by_hand: false,
        });
    }

    fn drop_encrypted_sessions(&mut self) {
        self.sessions
            .retain(|path, _| !is_encrypted_note_path(path));
    }

    fn notifications_list(&mut self) -> NotificationsListResult {
        let planning = self.planning_context();
        let feed = NotificationFeedContext {
            planning: &planning,
            agent_threads: &self.agent_threads,
            runtime_notifications: &self.runtime_notifications,
            read_ids: &self.read_notification_ids,
        };
        let result = {
            let open_vault = self.open.as_mut().map(|o| (&mut o.vault, &o.index));
            build_notifications_list(open_vault, &feed)
        };
        if let Some(open) = self.open.as_mut() {
            open.sync_events();
        }
        result
    }

    fn notifications_mark_all_read(&mut self) -> NotificationsMarkAllReadResult {
        let current = self.notifications_list();
        for item in current.items {
            self.read_notification_ids.insert(item.id);
        }
        for item in &mut self.runtime_notifications {
            item.read = true;
        }
        NotificationsMarkAllReadResult { unread_count: 0 }
    }

    fn push_runtime_notification(&mut self, item: NotificationItem) {
        self.runtime_notifications.push(item);
        if self.runtime_notifications.len() > 50 {
            let overflow = self.runtime_notifications.len() - 50;
            self.runtime_notifications.drain(..overflow);
        }
    }

    // ---- Wave 7A: Vault Lifecycle, Periodic Notes & Templates -----------------------------------

    fn trash_restore(&mut self, raw_trash_path: &str) -> Result<TrashRestoreResult, RpcError> {
        let fs = Arc::clone(&self.fs);
        let language = self.settings.language;
        let (result, vault_path) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let res = restore_from_trash(&mut open.vault, raw_trash_path)?;
            open.sync_events();
            let _ = with_newest(|| {
                keep_habit_days_of(
                    fs.as_ref(),
                    &mut open.vault,
                    &open.index,
                    &res.restored_path,
                    language,
                )
            });
            (res, open.vault.root_path().to_string())
        };
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });
        Ok(result)
    }

    fn trash_delete_permanent(
        &mut self,
        raw_trash_path: &str,
    ) -> Result<TrashDeleteResult, RpcError> {
        let (result, vault_path) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let res = delete_trash_permanently(&mut open.vault, raw_trash_path)?;
            open.sync_events();
            (res, open.vault.root_path().to_string())
        };
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });
        Ok(result)
    }

    fn trash_empty(&mut self) -> Result<TrashEmptyResult, RpcError> {
        let (result, vault_path) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let res = empty_vault_trash(&mut open.vault)?;
            open.sync_events();
            (res, open.vault.root_path().to_string())
        };
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });
        Ok(result)
    }

    fn history_restore(&mut self, params: &HistorySnapshotParams) -> Result<PageDetail, RpcError> {
        let norm = normalize_page_id(&params.page_id)?;
        let snapshot_id = params.snapshot_id.trim();
        if snapshot_id.is_empty() {
            return Err(RpcError::invalid_params("snapshotId cannot be empty"));
        }
        let ctx = self.view_context();
        let (vault_path, is_journal, detail) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let restored_content = load_verified_snapshot(&open.vault, &norm, snapshot_id)?;
            let dialect = dialect_config(open.vault.config());
            let is_journal = journal_date_from_path(&norm, &dialect).is_some();

            open.vault.set_history_reason("restore");
            let wrote = open
                .vault
                .write_text(&norm, &restored_content, ChangeSource::User);
            open.vault.set_history_reason("");
            if !wrote {
                return Err(RpcError::io(open.vault.error_string().to_string()));
            }
            open.sync_events();

            let content = open.vault.read_text(&norm).unwrap_or(restored_content);
            let session = self
                .sessions
                .entry(norm.clone())
                .or_insert_with(|| PageEditorSession::from_source(&content));
            session.sync_from_source(&content);
            let detail = build_page_detail(
                &mut open.vault,
                &open.index,
                session,
                &norm,
                &content,
                &open.favorites,
                &ctx,
            );
            (open.vault.root_path().to_string(), is_journal, detail)
        };
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: if is_journal {
                VaultChangeReason::Journal
            } else {
                VaultChangeReason::Pages
            },
        });
        Ok(detail)
    }

    /// What the clean-up offers at this moment: the notebook is compared with the disk first, as
    /// another program may have written into it a moment ago.
    fn cleanup_scan(&mut self) -> Result<brulion_notebook::CleanupScan, RpcError> {
        let now = self.moment();
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let changed = !open.vault.rescan().is_empty();
        open.sync_events();
        let scan = scan_vault_cleanup(
            &mut open.vault,
            &open.index,
            &open.favorites,
            &mut self.security.open_to_cleanup(now),
        );
        if changed {
            let vault_path = open.vault.root_path().to_string();
            self.note_index_changes();
            self.emit(ShellEvent::VaultChanged {
                vault_path,
                reason: VaultChangeReason::Pages,
            });
        }
        Ok(scan)
    }

    fn cleanup_trash(
        &mut self,
        params: &CleanupTrashParams,
    ) -> Result<CleanupTrashResult, RpcError> {
        // Not what was offered when the files were chosen: one may have got a link since.
        let offered = self.cleanup_scan()?;
        let (result, vault_path) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let res = trash_cleanup_paths(&mut open.vault, params, &offered);
            if !res.trashed_paths.is_empty() {
                open.sync_notes_gone(self.fs.as_ref(), &res.trashed_paths);
                for path in &res.trashed_paths {
                    if open.favorites.remove(path) {
                        save_favorite(&mut open.vault, path, false);
                    }
                    self.sessions.remove(path);
                }
            }
            (res, open.vault.root_path().to_string())
        };
        if !result.trashed_paths.is_empty() {
            let removed: HashSet<&str> = result.trashed_paths.iter().map(String::as_str).collect();
            self.tabs.retain(|tab| {
                !(tab.target.destination == DestinationKind::Page
                    && tab
                        .target
                        .page_id
                        .as_deref()
                        .is_some_and(|id| removed.contains(id)))
            });
            self.ensure_valid_tabs();
            self.emit(ShellEvent::VaultChanged {
                vault_path,
                reason: VaultChangeReason::Pages,
            });
        }
        Ok(result)
    }

    fn periodic_open(
        &mut self,
        params: &PeriodicOpenParams,
    ) -> Result<PeriodicOpenResult, RpcError> {
        // Opening makes no file (`open_periodic_note`): there is no change to tell of.
        let ctx = self.lifecycle_context();
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        open_periodic_note(&mut open.vault, params, &ctx)
    }

    fn macros_expand_with_runtime(
        &mut self,
        params: &crate::protocol::MacrosExpandParams,
    ) -> crate::protocol::MacrosExpandResult {
        let raw = params.source.trim();
        let inner = raw
            .strip_prefix("{{")
            .and_then(|s| s.strip_suffix("}}"))
            .unwrap_or(raw)
            .trim();
        let local = self.clock.now_local();
        let lang = self.settings.language;

        if !self.is_locked()
            && let Some(ext_rest) = inner.strip_prefix("ext:")
            && let Some(open) = self.open.as_mut()
        {
            let mut split = ext_rest.trim().splitn(2, char::is_whitespace);
            let target = split.next().unwrap_or("");
            let args = split.next().unwrap_or("").trim();
            let (ext_id, macro_name) = target.split_once('/').unwrap_or((target, ""));
            let ext_id = ext_id.trim();
            let macro_name = macro_name.trim();
            let root = open.vault.root_path().to_string();
            let outcome = self.ext_runtime.eval_wasm_macro(
                Arc::clone(&self.fs),
                Arc::clone(&self.clock),
                self.time_zone.clone(),
                &root,
                &open.vault,
                &open.index,
                &self.extension_enabled,
                ext_id,
                macro_name,
                args,
                params.page_path.as_deref(),
                params.page_title.as_deref(),
                lang,
            );
            match outcome {
                crate::ext_overlay::WasmEvalOutcome::Ok {
                    id,
                    title,
                    built_in,
                    text,
                } => {
                    return crate::protocol::MacrosExpandResult {
                        ok: true,
                        expanded: text,
                        state: "ok".into(),
                        extension_id: Some(id),
                        extension_title: Some(title),
                        extension_path: None,
                        built_in,
                        message: None,
                    };
                }
                crate::ext_overlay::WasmEvalOutcome::UnknownEntry {
                    id,
                    title,
                    built_in,
                } => {
                    return crate::protocol::MacrosExpandResult {
                        ok: false,
                        expanded: raw.to_owned(),
                        state: "unknown".into(),
                        extension_id: Some(id),
                        extension_title: Some(title),
                        extension_path: None,
                        built_in,
                        message: Some(format!("Unknown macro '{macro_name}' in '{ext_id}'.")),
                    };
                }
                crate::ext_overlay::WasmEvalOutcome::Disabled {
                    id,
                    title,
                    built_in,
                } => {
                    return crate::protocol::MacrosExpandResult {
                        ok: false,
                        expanded: raw.to_owned(),
                        state: "off".into(),
                        extension_id: Some(id),
                        extension_title: Some(title.clone()),
                        extension_path: None,
                        built_in,
                        message: Some(format!(
                            "Extension '{title}' is switched off on this device."
                        )),
                    };
                }
                crate::ext_overlay::WasmEvalOutcome::NotApproved { id, title, path } => {
                    return crate::protocol::MacrosExpandResult {
                        ok: false,
                        expanded: raw.to_owned(),
                        state: "approval".into(),
                        extension_id: Some(id),
                        extension_title: Some(title),
                        extension_path: Some(path),
                        built_in: false,
                        message: Some("Extension code requires approval before running.".into()),
                    };
                }
                crate::ext_overlay::WasmEvalOutcome::Error {
                    id,
                    title,
                    built_in,
                    message,
                } => {
                    return crate::protocol::MacrosExpandResult {
                        ok: false,
                        expanded: raw.to_owned(),
                        state: "error".into(),
                        extension_id: Some(id),
                        extension_title: Some(title),
                        extension_path: None,
                        built_in,
                        message: Some(message),
                    };
                }
                crate::ext_overlay::WasmEvalOutcome::NotInstalled => {}
            }
        }

        let root = self.open.as_ref().map(|o| o.vault.root_path().to_owned());
        let index = self.open.as_ref().map(|o| &o.index);
        crate::extensions_m9b::macros_expand(
            self.fs.as_ref(),
            root.as_deref(),
            index,
            &self.extension_enabled,
            params,
            lang,
            local.date(),
            local.time(),
        )
    }

    fn templates_insert_with_vars(
        &mut self,
        params: &TemplatesInsertParams,
    ) -> Result<crate::protocol::TemplatesInsertResult, RpcError> {
        let now = self.clock.now_local();
        let locked = self.is_locked();
        let fs = Arc::clone(&self.fs);
        let clock = Arc::clone(&self.clock);
        let tz = self.time_zone.clone();
        let lang = self.settings.language;
        let enabled = &self.extension_enabled;
        let ext_runtime = &mut self.ext_runtime;
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let root = open.vault.root_path().to_string();
        let template_path = paths::normalize(params.template_path.trim());
        let page_path = params.page_id.as_deref();
        let page_title = params.title.as_deref();
        if locked || page_path.is_some_and(is_encrypted_note_path) {
            return expand_template_for_insert_with_vars(
                &mut open.vault,
                &open.index,
                params,
                now,
                None,
            );
        }
        let raw = open
            .vault
            .read_text(&template_path)
            .ok_or_else(|| RpcError::not_found(format!("Template not found: {template_path}")))?;
        let title = params
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                params.page_id.as_deref().map(|pid| {
                    open.index
                        .note(pid)
                        .map(|n| n.title.clone())
                        .unwrap_or_else(|| paths::page_title(pid).to_string())
                })
            })
            .unwrap_or_else(|| "Untitled".to_string());
        let runtime_cell = std::cell::RefCell::new(ext_runtime);
        let vault_ref = &open.vault;
        let index_ref = &open.index;
        let resolver = |ext_id: &str, var_name: &str, args: &str| -> Option<String> {
            let mut rt = runtime_cell.borrow_mut();
            match rt.eval_wasm_variable(
                Arc::clone(&fs),
                Arc::clone(&clock),
                tz.clone(),
                &root,
                vault_ref,
                index_ref,
                enabled,
                ext_id,
                var_name,
                args,
                page_path,
                page_title,
                Some(now),
                Some(&template_path),
                lang,
            ) {
                crate::ext_overlay::WasmEvalOutcome::Ok { text, .. } => Some(text),
                _ => None,
            }
        };
        let (expanded, cursor_byte_offset) =
            crate::obsidian_features::expand_template_text_with_vars(
                &raw,
                &title,
                now,
                Some(&resolver),
            );
        let cursor_offset =
            cursor_byte_offset.map(|b| expanded[..b.min(expanded.len())].encode_utf16().count());
        Ok(crate::protocol::TemplatesInsertResult {
            expanded,
            cursor_offset,
        })
    }

    fn prime_unwritten_today(&mut self, today: jiff::civil::Date) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let path = brulion_notebook::journals::day_note(&mut open.vault, today)
            .to_open()
            .to_owned();
        self.prime_unwritten_path(&path);
    }

    fn prime_unwritten_path(&mut self, norm: &str) {
        if self.is_locked() || is_encrypted_note_path(norm) {
            return;
        }
        let (now, locale) = self.now_and_locale();
        let fs = Arc::clone(&self.fs);
        let clock = Arc::clone(&self.clock);
        let tz = self.time_zone.clone();
        let lang = self.settings.language;
        let enabled = &self.extension_enabled;
        let ext_runtime = &mut self.ext_runtime;
        let Some(open) = self.open.as_mut() else {
            return;
        };
        if open.vault.exists(norm) {
            return;
        }
        let root = open.vault.root_path().to_string();
        let template_path = paths::normalize(&open.vault.config().journal_template);
        let raw_template = if template_path.is_empty() {
            None
        } else {
            open.vault.read_text(&template_path)
        };
        let Some(raw_template) = raw_template else {
            return;
        };
        let Some(day) = brulion_markdown::journal_date_from_path(
            norm,
            &brulion_notebook::dialect_config(open.vault.config()),
        ) else {
            return;
        };
        let runtime_cell = std::cell::RefCell::new(ext_runtime);
        let vault_ref = &open.vault;
        let index_ref = &open.index;
        let resolver = |ext_id: &str, var_name: &str, args: &str| -> Option<String> {
            let mut rt = runtime_cell.borrow_mut();
            match rt.eval_wasm_variable(
                Arc::clone(&fs),
                Arc::clone(&clock),
                tz.clone(),
                &root,
                vault_ref,
                index_ref,
                enabled,
                ext_id,
                var_name,
                args,
                Some(norm),
                Some(paths::page_title(norm)),
                Some(day.to_datetime(now.datetime.time())),
                Some(template_path.as_str()),
                lang,
            ) {
                crate::ext_overlay::WasmEvalOutcome::Ok { text, .. } => Some(text),
                _ => None,
            }
        };
        let resolved_cache =
            std::cell::RefCell::new(std::collections::HashMap::<String, String>::new());
        {
            let _ = brulion_markdown::templates::apply_template(
                &raw_template,
                &brulion_markdown::templates::TemplateVars {
                    now: day.to_datetime(now.datetime.time()),
                    title: paths::page_title(norm),
                    locale,
                    end: None,
                    variable: Some(&|ext_id: &str, var_name: &str, args: &str| {
                        let key = format!("{ext_id}\0{var_name}\0{args}");
                        if let Some(v) = resolved_cache.borrow().get(&key) {
                            return Some(v.clone());
                        }
                        let v = resolver(ext_id, var_name, args)?;
                        resolved_cache.borrow_mut().insert(key, v.clone());
                        Some(v)
                    }),
                },
            );
        }
        let resolved_cache = resolved_cache.into_inner();
        let cached_resolver = |ext_id: &str, var_name: &str, args: &str| -> Option<String> {
            resolved_cache
                .get(&format!("{ext_id}\0{var_name}\0{args}"))
                .cloned()
        };
        let _ = self.unwritten.start_text_with_vars(
            &mut open.vault,
            norm,
            &now,
            locale,
            Some(&cached_resolver),
        );
    }

    fn templates_create_page(
        &mut self,
        params: &TemplateCreatePageParams,
    ) -> Result<TemplateCreatePageResult, RpcError> {
        let ctx = self.lifecycle_context();
        let default_mode = self.settings.default_note_mode;
        let locked = self.is_locked();
        let fs = Arc::clone(&self.fs);
        let clock = Arc::clone(&self.clock);
        let tz = self.time_zone.clone();
        let lang = self.settings.language;
        let enabled = &self.extension_enabled;
        let ext_runtime = &mut self.ext_runtime;
        let (result, vault_path) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let root = open.vault.root_path().to_string();
            let template_path = paths::normalize(params.template_path.trim());
            let page_title = params.title.trim();
            let res = if locked {
                create_page_from_template_with_vars(
                    &mut open.vault,
                    params,
                    default_mode,
                    &ctx,
                    None,
                )?
            } else {
                let raw_template = open.vault.read_text(&template_path).ok_or_else(|| {
                    RpcError::not_found(format!("Template not found: {template_path}"))
                })?;
                let resolved_cache =
                    std::cell::RefCell::new(std::collections::HashMap::<String, String>::new());
                {
                    let runtime_cell = std::cell::RefCell::new(ext_runtime);
                    let vault_ref = &open.vault;
                    let index_ref = &open.index;
                    let _ = brulion_markdown::templates::apply_template(
                        &raw_template,
                        &brulion_markdown::templates::TemplateVars {
                            now: ctx.now_local,
                            title: page_title,
                            locale: lang.to_dates_locale(),
                            end: None,
                            variable: Some(&|ext_id: &str, var_name: &str, args: &str| {
                                let key = format!("{ext_id}\0{var_name}\0{args}");
                                if let Some(v) = resolved_cache.borrow().get(&key) {
                                    return Some(v.clone());
                                }
                                let mut rt = runtime_cell.borrow_mut();
                                match rt.eval_wasm_variable(
                                    Arc::clone(&fs),
                                    Arc::clone(&clock),
                                    tz.clone(),
                                    &root,
                                    vault_ref,
                                    index_ref,
                                    enabled,
                                    ext_id,
                                    var_name,
                                    args,
                                    None,
                                    Some(page_title),
                                    Some(ctx.now_local),
                                    Some(&template_path),
                                    lang,
                                ) {
                                    crate::ext_overlay::WasmEvalOutcome::Ok { text, .. } => {
                                        resolved_cache.borrow_mut().insert(key, text.clone());
                                        Some(text)
                                    }
                                    _ => None,
                                }
                            }),
                        },
                    );
                }
                let resolved_cache = resolved_cache.into_inner();
                let cached_resolver =
                    |ext_id: &str, var_name: &str, args: &str| -> Option<String> {
                        resolved_cache
                            .get(&format!("{ext_id}\0{var_name}\0{args}"))
                            .cloned()
                    };
                create_page_from_template_with_vars(
                    &mut open.vault,
                    params,
                    default_mode,
                    &ctx,
                    Some(&cached_resolver),
                )?
            };
            open.sync_events();
            (res, open.vault.root_path().to_string())
        };
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });
        Ok(result)
    }

    fn templates_save_from_page(
        &mut self,
        params: &TemplateSaveFromPageParams,
    ) -> Result<TemplateSaveFromPageResult, RpcError> {
        let (result, vault_path) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let res = save_template_from_page(&mut open.vault, params)?;
            open.sync_events();
            (res, open.vault.root_path().to_string())
        };
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });
        Ok(result)
    }

    // ---- Support helpers ------------------------------------------------------------------------

    fn require_vault(&self) -> Result<&OpenVault, RpcError> {
        self.open.as_ref().ok_or_else(RpcError::vault_not_open)
    }

    fn lifecycle_context(&self) -> LifecycleContext {
        LifecycleContext {
            now_local: self.clock.now_local(),
            tz: self.time_zone.clone(),
            language: self.settings.language,
        }
    }

    /// The moment and the language a day's starting text is filled in for (`crate::unwritten`).
    fn now_and_locale(&self) -> (Now, UiLocale) {
        (
            Now::new(self.clock.now_local(), self.time_zone.clone()),
            self.settings.language.to_dates_locale(),
        )
    }

    fn view_context(&self) -> ViewContext {
        ViewContext {
            today: self.clock.now_local().date(),
            tz: self.time_zone.clone(),
            language: self.settings.language,
        }
    }

    /// The daily notes a habit's check has changed: their open editors follow, the windows hear.
    fn follow_habit_check(&mut self, modified: &[(String, String)]) {
        for (path, text) in modified {
            if let Some(session) = self.sessions.get_mut(path) {
                session.sync_from_source(text);
            }
        }
        if let Some(open) = &self.open
            && !modified.is_empty()
        {
            let vault_path = open.vault.root_path().to_string();
            self.emit(ShellEvent::VaultChanged {
                vault_path,
                reason: VaultChangeReason::Journal,
            });
        }
    }

    fn planning_context(&self) -> PlanningContext {
        let (waiting_agents_count, _) = self.agent_counts();
        PlanningContext {
            now_local: self.clock.now_local(),
            tz: self.time_zone.clone(),
            language: self.settings.language,
            waiting_agents_count,
        }
    }

    fn agent_counts(&self) -> (usize, usize) {
        let waiting = self
            .agent_threads
            .iter()
            .filter(|t| t.state == AgentThreadState::Waiting)
            .count();
        let running = self
            .agent_threads
            .iter()
            .filter(|t| t.state == AgentThreadState::Working)
            .count();
        (waiting, running)
    }

    fn refresh_conflict_count(&mut self) {
        let copies = self.open.as_mut().map_or_else(Vec::new, |o| {
            let copies = conflict_copies(&mut o.vault);
            o.sync_events();
            copies
        });
        let count = copies.len();
        self.fs_tracker
            .watch(self.open.as_ref().map_or_else(HashSet::new, |open| {
                copies
                    .iter()
                    .flat_map(|(copy, original)| [copy, original])
                    .map(|path| open.vault.absolute_path(path))
                    .collect()
            }));
        self.conflict_originals = copies.into_iter().map(|(_, original)| original).collect();
        self.sync_status.conflict_count = count;
        if count > 0 {
            self.sync_status.state = SyncStateKind::Conflict;
        } else if self.sync_status.state == SyncStateKind::Conflict {
            self.sync_status.state = SyncStateKind::Local;
        }
    }

    /// Counts the conflict copies again and tells it ([`ShellEvent::SyncStatus`]).
    fn emit_conflicts(&mut self) {
        self.refresh_conflict_count();
        self.emit(ShellEvent::SyncStatus {
            status: self.sync_status.clone(),
        });
    }

    fn recent_vaults_with_availability(&self) -> Vec<RecentVault> {
        self.recent_vaults
            .iter()
            .cloned()
            .map(|mut rv| {
                rv.available = Some(self.fs.metadata(&rv.path).is_some_and(|m| m.is_dir()));
                rv
            })
            .collect()
    }

    fn record_recent_vault(&mut self, name: &str, path: &str) {
        let opened = iso_date(self.clock.now_local().date());
        self.recent_vaults.retain(|v| v.path != path);
        self.recent_vaults.insert(
            0,
            RecentVault {
                name: name.to_string(),
                path: path.to_string(),
                last_opened: opened,
                sync_label: Some(self.sync_status.provider.clone()),
                available: Some(true),
            },
        );
        self.recent_vaults.truncate(10);
        self.bump_state_revision();
    }

    fn retarget_tabs(&mut self, old_path: &str, new_path: &str, new_title: &str) {
        for tab in &mut self.tabs {
            if tab.target.destination == DestinationKind::Page
                && tab.target.page_id.as_deref() == Some(old_path)
            {
                tab.target.page_id = Some(new_path.to_string());
                tab.title = new_title.to_string();
            }
        }
    }

    fn retarget_folder_tabs(&mut self, old_folder: &str, new_folder: &str) {
        let prefix = format!("{old_folder}/");
        let rewrite = |slot: &mut Option<String>| {
            if let Some(current) = slot.as_deref()
                && let Some(tail) = current.strip_prefix(&prefix)
            {
                *slot = Some(format!("{new_folder}/{tail}"));
            }
        };
        for tab in &mut self.tabs {
            rewrite(&mut tab.target.page_id);
            rewrite(&mut tab.target.canvas_id);
            rewrite(&mut tab.target.base_id);
            rewrite(&mut tab.target.file_path);
        }
    }

    /// After `page.merge` deleted `source`: its tabs show `target` instead, with `target` open in
    /// one tab only — the target's own tab when it had one, else the first of the source's. The
    /// active tab stays on the merged page; a pinned source tab leaves its keeper pinned.
    fn merge_tabs_into(&mut self, source: &str, target: &str, target_title: &str) {
        let shows = |tab: &TabItem, page: &str| {
            tab.target.destination == DestinationKind::Page
                && tab.target.page_id.as_deref() == Some(page)
        };
        let source_tabs: Vec<(String, bool)> = self
            .tabs
            .iter()
            .filter(|tab| shows(tab, source))
            .map(|tab| (tab.id.clone(), tab.pinned == Some(true)))
            .collect();
        if source_tabs.is_empty() {
            return;
        }
        let keeper = self
            .tabs
            .iter()
            .find(|tab| shows(tab, target))
            .map(|tab| tab.id.clone())
            .unwrap_or_else(|| source_tabs[0].0.clone());
        let was_active = source_tabs.iter().any(|(id, _)| *id == self.active_tab_id);
        let pinned = source_tabs.iter().any(|(_, pinned)| *pinned);
        self.tabs
            .retain(|tab| tab.id == keeper || !shows(tab, source));
        if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == keeper) {
            if shows(tab, source) {
                tab.target.page_id = Some(target.to_string());
                tab.title = target_title.to_string();
            }
            if pinned {
                tab.pinned = Some(true);
            }
        }
        if was_active {
            self.active_tab_id = keeper;
        }
        self.ensure_valid_tabs();
    }

    fn relocalize_tabs(&mut self) {
        let language = self.settings.language;
        for tab in &mut self.tabs {
            if tab.target.page_id.is_some() {
                continue;
            }
            let is_default_title = [UiLanguage::Pl, UiLanguage::En, UiLanguage::De]
                .into_iter()
                .any(|lang| tab.title == destination_label(tab.target.destination, lang));
            if is_default_title {
                tab.title = destination_label(tab.target.destination, language);
            }
        }
    }

    fn ensure_valid_tabs(&mut self) {
        if self.tabs.is_empty() {
            let tab = default_journal_tab(self.settings.language);
            self.active_tab_id = tab.id.clone();
            self.tabs.push(tab);
        } else if !self.tabs.iter().any(|t| t.id == self.active_tab_id) {
            self.active_tab_id = self.tabs[0].id.clone();
        }
    }

    fn emit(&mut self, event: ShellEvent) {
        self.events.push(event);
    }

    /// What is encrypted now is not kept readable for an undo of the last replace.
    fn forget_replaced_text(&mut self, page_id: &str) {
        if let Some(undo) = self.replace_undo.as_mut() {
            undo.forget(page_id);
            if undo.is_empty() {
                self.replace_undo = None;
            }
        }
    }

    fn next_id(&mut self, prefix: &str) -> String {
        self.id_counter += 1;
        format!("{prefix}-{}", self.id_counter)
    }

    /// Generates a restart-safe, cross-device collision-free identifier combining UTC
    /// milliseconds, a monotonic counter, and 8 CSPRNG bytes.
    fn fresh_unique_id(clock: &dyn Clock, counter: &mut u64, prefix: &str) -> String {
        *counter = counter.wrapping_add(1);
        let ts = u64::try_from(clock.now_utc_ms()).unwrap_or(0);
        let mut rand = [0u8; 8];
        brulion_crypto::system_random(&mut rand);
        let mut hex = String::with_capacity(16);
        for b in rand {
            use std::fmt::Write as _;
            let _ = write!(&mut hex, "{b:02x}");
        }
        format!("{prefix}-{ts:x}-{}-{hex}", *counter)
    }

    /// Generates a restart-safe, cross-device collision-free identifier combining UTC
    /// milliseconds, the monotonic session counter, and 8 CSPRNG bytes.
    fn next_unique_id(&mut self, prefix: &str) -> String {
        Self::fresh_unique_id(self.clock.as_ref(), &mut self.id_counter, prefix)
    }

    fn next_thread_id(&mut self) -> String {
        loop {
            let candidate = self.next_unique_id("thread");
            if !self.agent_threads.iter().any(|t| t.id == candidate)
                && !self.agent_thread_files.contains_key(&candidate)
            {
                return candidate;
            }
        }
    }

    fn next_message_id(&mut self) -> String {
        loop {
            let candidate = self.next_unique_id("msg");
            let collides = self
                .agent_threads
                .iter()
                .any(|t| t.messages.iter().any(|m| m.id == candidate));
            if !collides {
                return candidate;
            }
        }
    }
}

/// Outcome of persisting owed agent turns directly into a notebook's `.brulion/chats/` folder
/// on exit (when another notebook is open or App Lock is engaged).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PersistOwedTurnsOutcome {
    /// Turns successfully merged and atomically persisted into their thread files.
    pub persisted: usize,
    /// Turns skipped because their thread no longer exists in that notebook (e.g. deleted).
    pub gone: usize,
    /// Turns refused or failed (e.g. encrypted thread file, invalid vault root, or I/O error).
    pub refused: usize,
}

/// Returns `true` when raw file bytes represent an encrypted payload (Brulion E2EE `BRLN` /
/// published `BRL1` binary header, or a non-blank Meld Encrypt `.mdenc` JSON envelope).
fn is_encrypted_thread_payload(bytes: &[u8]) -> bool {
    if bytes.starts_with(b"BRLN") || bytes.starts_with(b"BRL1") {
        return true;
    }
    std::str::from_utf8(bytes).ok().is_some_and(|text| {
        brulion_encryption::meld::read_note_file(text).is_ok_and(|note| !note.blank)
    })
}

/// Normalizes a filename for case- and NFC/NFD-insensitive sibling comparison.
fn fold_thread_filename(name: &str) -> String {
    brulion_util::unicode::nfc(name).to_lowercase()
}

/// Returns `true` when `dir` already contains an encrypted `.mdenc`/`.encrypted` sibling for
/// `candidate` (e.g. `thread-1.json.mdenc`, `thread-1.mdenc`, `thread-1.encrypted`, in any case
/// or Unicode normalization form).
fn has_encrypted_thread_sibling(fs: &dyn VaultFs, dir: &str, candidate: &str) -> bool {
    let cand_full = fold_thread_filename(candidate);
    let cand_stem = fold_thread_filename(candidate.strip_suffix(".json").unwrap_or(candidate));
    let Ok(entries) = fs.read_dir(dir) else {
        return false;
    };
    entries.into_iter().any(|entry| {
        if !is_encrypted_note_path(&entry) {
            return false;
        }
        let stripped = fold_thread_filename(strip_encrypted_extension(&entry));
        stripped == cand_full || stripped == cand_stem
    })
}

/// For legacy `ai-note-<hash>` threads imported from `AI/*.md`, returns `true` if `vault_root`
/// keeps a matching encrypted `AI/*.mdenc` / `AI/*.encrypted` note so we never write a plaintext
/// `.brulion/chats/*.json` copy beside it.
fn has_encrypted_legacy_ai_note(fs: &dyn VaultFs, vault_root: &str, thread_id: &str) -> bool {
    if !thread_id.starts_with("ai-note-") || vault_root.is_empty() {
        return false;
    }
    let root = vault_root.trim_end_matches('/');
    let Ok(top_entries) = fs.read_dir(root) else {
        return false;
    };
    for top in top_entries {
        if !top.eq_ignore_ascii_case("ai") {
            continue;
        }
        let ai_dir = format!("{root}/{top}");
        let Ok(entries) = fs.read_dir(&ai_dir) else {
            continue;
        };
        for entry in entries {
            if !is_encrypted_note_path(&entry) {
                continue;
            }
            let stem = strip_encrypted_extension(&entry);
            let md_rel = format!("{top}/{stem}.md");
            if format!("ai-note-{}", brulion_text::content_hash(&md_rel)) == thread_id {
                return true;
            }
            let canonical_rel = format!("AI/{stem}.md");
            if format!("ai-note-{}", brulion_text::content_hash(&canonical_rel)) == thread_id {
                return true;
            }
        }
    }
    false
}

/// Reads persisted `.brulion/chats/*.json` threads from `vault_root`, prioritizing canonical files
/// over sync conflict copies so conflict copies stay untouched and original filenames win.
fn load_chat_json_threads(
    fs: &dyn VaultFs,
    vault_root: &str,
) -> (
    Vec<AgentThread>,
    HashMap<String, ThreadFile>,
    HashSet<String>,
) {
    let dir = AppShell::chats_dir_for_root(vault_root);
    let mut loaded: Vec<AgentThread> = Vec::new();
    let mut files: HashMap<String, ThreadFile> = HashMap::new();
    let mut seen_ids: HashSet<String> = HashSet::new();

    if let Ok(names) = fs.read_dir(&dir) {
        let mut entries: Vec<(String, Option<String>)> = names
            .into_iter()
            .filter(|name| name.ends_with(".json") && !name.starts_with('.'))
            .map(|name| {
                let original = conflict_original(&format!("{CHATS_FOLDER}/{name}"))
                    .map(|original| paths::basename(&original).to_owned());
                (name, original)
            })
            .collect();
        entries.sort_by(|(a, a_original), (b, b_original)| {
            a_original
                .is_some()
                .cmp(&b_original.is_some())
                .then_with(|| a.cmp(b))
        });
        for (name, original) in entries {
            let path = format!("{dir}/{name}");
            let Ok(Some(bytes)) = fs.read(&path, THREAD_FILE_LIMIT) else {
                continue;
            };
            if let Ok(thread) = serde_json::from_slice::<AgentThread>(&bytes)
                && !thread.id.trim().is_empty()
                && seen_ids.insert(thread.id.clone())
            {
                files.insert(
                    thread.id.clone(),
                    ThreadFile {
                        name: original.unwrap_or(name),
                        base: ThreadBase::of(&thread),
                    },
                );
                loaded.push(thread);
            }
        }
    }
    (loaded, files, seen_ids)
}

/// Resolves the target filename for `thread_id` in `dir`, refusing any write over or beside an
/// encrypted thread file, sync conflict copy, or another thread's file.
fn agent_thread_file_in_dir(
    fs: &dyn VaultFs,
    vault_root: &str,
    dir: &str,
    thread_files: &HashMap<String, ThreadFile>,
    thread_id: &str,
) -> Option<(String, Option<AgentThread>)> {
    if has_encrypted_legacy_ai_note(fs, vault_root, thread_id) {
        return None;
    }
    let preferred = AppShell::safe_chat_filename(thread_id);
    let stem = preferred.trim_end_matches(".json").to_string();
    let known = thread_files.get(thread_id).map(|file| file.name.clone());
    if let Some(ref known_name) = known
        && (is_encrypted_note_path(known_name) || has_encrypted_thread_sibling(fs, dir, known_name))
    {
        return None;
    }
    if is_encrypted_note_path(&preferred) || has_encrypted_thread_sibling(fs, dir, &preferred) {
        return None;
    }
    let candidates = known
        .iter()
        .cloned()
        .chain(std::iter::once(preferred.clone()))
        .chain((2..100).map(|n| format!("{stem}-{n}.json")));
    for name in candidates {
        if is_encrypted_note_path(&name)
            || conflict_original(&format!("{CHATS_FOLDER}/{name}")).is_some()
        {
            continue;
        }
        let path = format!("{dir}/{name}");
        if fs.metadata(&path).is_none() {
            return Some((name, None));
        }
        if let Ok(Some(bytes)) = fs.read(&path, THREAD_FILE_LIMIT) {
            if let Ok(on_disk) = serde_json::from_slice::<AgentThread>(&bytes)
                && on_disk.id == thread_id
            {
                return Some((name, Some(on_disk)));
            }
            if is_encrypted_thread_payload(&bytes)
                && (known.as_deref() == Some(name.as_str()) || name == preferred)
            {
                return None;
            }
        }
    }
    None
}

/// Atomically merges and persists `thread` into `vault_root/.brulion/chats/`, returning `None`
/// if the file is encrypted or cannot be safely written.
fn persist_agent_thread_in_dir(
    fs: &dyn VaultFs,
    vault_root: &str,
    thread_files: &mut HashMap<String, ThreadFile>,
    thread: &AgentThread,
    withdrawn: Option<&str>,
) -> Option<AgentThread> {
    let dir = AppShell::chats_dir_for_root(vault_root);
    if !fs.create_dir_all(&dir) {
        return None;
    }
    let (fname, mut on_disk) =
        agent_thread_file_in_dir(fs, vault_root, &dir, thread_files, &thread.id)?;
    if let (Some(id), Some(on_disk)) = (withdrawn, &mut on_disk) {
        on_disk.messages.retain(|m| m.id != id);
    }
    let written = match on_disk {
        Some(on_disk) if on_disk != *thread => {
            let base = thread_files.get(&thread.id).map(|f| &f.base);
            merge_thread(thread, &on_disk, base)
        }
        _ => thread.clone(),
    };
    let bytes = serde_json::to_vec_pretty(&written).ok()?;
    let final_path = format!("{dir}/{fname}");
    let tmp_path = format!("{dir}/.{fname}.tmp");
    let replaced = if let Ok(mut writer) = fs.create_truncate(&tmp_path)
        && std::io::Write::write_all(&mut *writer, &bytes).is_ok()
        && writer.sync().is_ok()
    {
        drop(writer);
        matches!(fs.replace(&tmp_path, &final_path), Replaced::Done)
    } else {
        false
    };
    if replaced {
        thread_files.insert(
            written.id.clone(),
            ThreadFile {
                name: fname,
                base: ThreadBase::of(&written),
            },
        );
        Some(written)
    } else {
        let _ = fs.remove_file(&tmp_path);
        None
    }
}

/// Applies `AgentsRecordTurnParams` mutations to `thread`, returning any withdrawn user message ID.
fn apply_record_turn_to_thread(
    thread: &mut AgentThread,
    params: AgentsRecordTurnParams,
    now_ms: i64,
    now_label: String,
    next_msg_id: &mut impl FnMut() -> String,
) -> Option<String> {
    if let Some(title) = AppShell::non_empty_trimmed(params.title) {
        thread.title = title.chars().take(80).collect();
    }
    if let Some(project) = AppShell::non_empty_trimmed(params.project) {
        thread.project = project;
    }
    if let Some(m) = AppShell::non_empty_trimmed(params.model) {
        thread.model = m;
    }
    if let Some(mode) = params.mode {
        thread.mode = mode;
    }
    if let Some(notes_access) = params.notes_access {
        thread.notes_access = Some(notes_access);
    }
    AppShell::apply_opt_trimmed(&mut thread.acp_agent_id, params.acp_agent_id);
    AppShell::apply_opt_trimmed(&mut thread.acp_session_id, params.acp_session_id);
    AppShell::apply_opt_trimmed(&mut thread.worktree_path, params.worktree_path);
    AppShell::apply_opt_trimmed(&mut thread.branch, params.branch);
    AppShell::apply_opt_trimmed(&mut thread.env_mode, params.env_mode);
    AppShell::apply_opt_trimmed(&mut thread.target_device_id, params.target_device_id);
    AppShell::apply_opt_trimmed(&mut thread.parent_thread_id, params.parent_thread_id);
    AppShell::apply_opt_trimmed(
        &mut thread.fork_from_message_id,
        params.fork_from_message_id,
    );
    AppShell::apply_opt_trimmed(&mut thread.branch_label, params.branch_label);

    let withdrawn = params.withdraw_message_id.filter(|id| {
        thread
            .messages
            .iter()
            .find(|m| m.id == *id)
            .is_some_and(|m| m.role == AgentMessageRole::User)
    });
    if let Some(id) = &withdrawn {
        thread.messages.retain(|m| m.id != *id);
    }

    let user_text = params.user_message.filter(|s| !s.trim().is_empty());
    let has_assistant_payload = params
        .assistant_message
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
        || params.proposed_changes.is_some()
        || params.question.is_some()
        || params.drawings.is_some();

    if let Some(user_text) = user_text {
        thread.messages.push(AgentMessage {
            id: next_msg_id(),
            role: AgentMessageRole::User,
            text: user_text,
            timestamp: now_label.clone(),
            thinking: None,
            work_log: None,
            plan: None,
            approval: None,
            changed_files: None,
            proposed_changes: None,
            question: None,
            drawings: None,
        });
    }
    if has_assistant_payload {
        let proposed = params.proposed_changes;
        if let Some(ref changes) = proposed {
            thread.changed_files_count = thread.changed_files_count.max(changes.len());
        }
        thread.messages.push(AgentMessage {
            id: next_msg_id(),
            role: AgentMessageRole::Assistant,
            text: params.assistant_message.unwrap_or_default(),
            timestamp: now_label.clone(),
            thinking: params.thinking.filter(|s| !s.trim().is_empty()),
            work_log: params.work_log.filter(|s| !s.trim().is_empty()),
            plan: None,
            approval: None,
            changed_files: params.changed_files,
            proposed_changes: proposed,
            question: params.question,
            drawings: params.drawings,
        });
    }
    if let Some(upd) = params.change_status_update {
        for msg in &mut thread.messages {
            if msg.id == upd.message_id
                && let Some(changes) = msg.proposed_changes.as_mut()
            {
                for ch in changes.iter_mut() {
                    if ch.id == upd.change_id {
                        ch.status = upd.status.clone();
                    }
                }
            }
        }
    }
    if let Some(ans) = params.question_answer_update {
        for msg in &mut thread.messages {
            if msg.id == ans.message_id
                && let Some(q) = msg.question.as_mut()
            {
                q.selected_option_id = ans.option_id.clone();
                q.custom_answer = ans.custom_answer.clone();
            }
        }
    }
    thread.updated_ago = now_label;
    thread.updated_at_ms = now_ms;
    thread.state = AgentThreadState::Idle;
    withdrawn
}

/// After a page was renamed to `title`: its habit goes along. The page is renamed all the same when
/// that fails; the habit then stays under its old name.
fn rename_habit_with_page(
    fs: &dyn VaultFs,
    open: &mut OpenVault,
    habit: Option<HabitOfPage>,
    title: &str,
    language: UiLanguage,
) {
    let Some(habit) = habit else {
        return;
    };
    let renamed = rename_habit_of_page(fs, &mut open.vault, &open.index, habit, title, language);
    if let Err(e) = renamed {
        log::warn!(
            "the habit of a renamed page keeps its old name: {}",
            e.message
        );
    }
}

const HABITS_STORE_FILE: StoreFile = StoreFile {
    rel: ".brulion/habits.json",
    limit: 4 * 1024 * 1024,
};

fn read_day_set(val: Option<&JsonValue>) -> std::collections::BTreeSet<String> {
    val.and_then(JsonValue::as_object)
        .into_iter()
        .flat_map(|months| {
            months.iter().flat_map(|(month, days)| {
                days.as_str().into_iter().flat_map(move |s| {
                    s.split_whitespace()
                        .map(move |day| format!("{month}-{day}"))
                })
            })
        })
        .collect()
}

fn write_day_set(days: &std::collections::BTreeSet<String>) -> Option<JsonValue> {
    if days.is_empty() {
        return None;
    }
    let mut months: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for (month, day) in days.iter().filter_map(|d| d.rsplit_once('-')) {
        months.entry(month.to_string()).or_default().push(day);
    }
    let map: serde_json::Map<String, JsonValue> = months
        .into_iter()
        .map(|(m, ds)| (m, JsonValue::String(ds.join(" "))))
        .collect();
    Some(JsonValue::Object(map))
}

fn read_iso_date_array(val: Option<&JsonValue>) -> std::collections::BTreeSet<String> {
    val.and_then(JsonValue::as_array)
        .into_iter()
        .flatten()
        .filter_map(JsonValue::as_str)
        .map(str::to_owned)
        .collect()
}

fn write_iso_date_array(days: &std::collections::BTreeSet<String>) -> JsonValue {
    JsonValue::Array(days.iter().cloned().map(JsonValue::String).collect())
}

fn day_of_any_note(
    path: &str,
    dialect: &brulion_markdown::VaultConfig,
) -> Option<brulion_dates::Date> {
    if !is_encrypted_note_path(path) {
        return journal_date_from_path(path, dialect);
    }
    let (stem, _) = path.rsplit_once('.')?;
    journal_date_from_path(&format!("{stem}.md"), dialect)
}

fn is_habit_check_tag(tag: &str) -> bool {
    matches!(fold_key(tag).as_str(), "nawyk" | "habit")
}

fn habit_check_of_block(block: &Block) -> Option<(&str, u8)> {
    let task = block.task.as_ref()?;
    if !block.tags.iter().any(|t| is_habit_check_tag(t))
        || block.properties.contains_key("habit")
        || block.properties.contains_key("nawyk")
    {
        return None;
    }
    let rank = match task.status {
        TaskStatus::Done => 2,
        TaskStatus::Cancelled => 1,
        _ => 0,
    };
    Some((&task.text, rank))
}

fn habit_check_identity(text: &str) -> (String, std::collections::BTreeSet<String>) {
    let key = fold_key(&plain_words(text));
    let tags = find_tags(text)
        .iter()
        .filter(|tag| !is_habit_check_tag(&tag.name))
        .map(|tag| fold_key(&tag.name))
        .collect();
    (key, tags)
}

/// Habit IDs explicitly cleared for `day_iso` in `.brulion/habits.json` while their daily note
/// was encrypted (and not re-ticked since).
fn cleared_habit_ids_for_day(fs: &dyn VaultFs, vault_root: &str, day_iso: &str) -> Vec<String> {
    let Ok(read) = read_store(fs, vault_root, HABITS_STORE_FILE) else {
        return Vec::new();
    };
    let Some(file) = read.json else {
        return Vec::new();
    };
    let Some(habits) = file.get("habits").and_then(JsonValue::as_array) else {
        return Vec::new();
    };
    habits
        .iter()
        .filter_map(|habit| {
            let id = habit.get("id")?.as_str()?;
            let cleared = read_day_set(habit.get("clearedDates"));
            if !cleared.contains(day_iso) {
                return None;
            }
            let completed = read_iso_date_array(habit.get("completedDates"));
            let skipped = read_iso_date_array(habit.get("skippedDates"));
            if completed.contains(day_iso) || skipped.contains(day_iso) {
                return None;
            }
            Some(id.to_owned())
        })
        .collect()
}

/// Reconciles `.brulion/habits.json` and `VaultIndex` after `old_path` was relocated to
/// `new_path`, handling `.mdenc -> .mdenc` daily-note renames without dropping or duplicating days.
fn reconcile_habits_after_relocation(
    fs: &dyn VaultFs,
    open: &mut OpenVault,
    old_path: &str,
    new_path: &str,
    enc_plaintext: Option<&str>,
    language: UiLanguage,
) {
    if is_encrypted_note_path(old_path) && is_encrypted_note_path(new_path) {
        let dialect = dialect_config(open.vault.config());
        if let (Some(old_date), Some(new_date)) = (
            day_of_any_note(old_path, &dialect),
            day_of_any_note(new_path, &dialect),
        ) {
            if old_date == new_date {
                open.sync_events();
                return;
            }
            let old_iso = iso_date(old_date);
            let new_iso = iso_date(new_date);
            let other_encrypted_on_old = open.vault.files().into_iter().any(|f| {
                f.path != old_path
                    && is_encrypted_note_path(&f.path)
                    && day_of_any_note(&f.path, &dialect) == Some(old_date)
            });
            if enc_plaintext.is_none() && other_encrypted_on_old {
                open.sync_notes_gone(fs, &[old_path.to_string()]);
                return;
            }
            let mut sibling_checks: Vec<(String, u8)> = Vec::new();
            for journal in open.index.journals().iter() {
                if journal.date == old_date
                    && journal.path.as_ref() != old_path
                    && let Some(note) = open.index.note(&journal.path)
                {
                    for (text, rank) in note.blocks.iter().filter_map(habit_check_of_block) {
                        sibling_checks.push((text.to_string(), rank));
                    }
                }
            }
            for (copy_path, original_path) in conflict_copies(&mut open.vault) {
                if journal_date_from_path(&original_path, &dialect) == Some(old_date)
                    && let Some(text) = open.vault.read_text(&copy_path)
                {
                    let parsed = parse_note(&copy_path, &text, &dialect, &TimeZone::UTC);
                    for (text, rank) in parsed.blocks.iter().filter_map(habit_check_of_block) {
                        sibling_checks.push((text.to_string(), rank));
                    }
                }
            }
            let moved_checks: Option<Vec<(String, u8)>> = enc_plaintext.map(|text| {
                let parsed = parse_note(old_path, text, &dialect, &TimeZone::UTC);
                parsed
                    .blocks
                    .iter()
                    .filter_map(habit_check_of_block)
                    .map(|(t, r)| (t.to_string(), r))
                    .collect()
            });
            let vault_root = open.vault.root_path().to_string();
            let _ = with_newest(|| {
                let read = read_store(fs, &vault_root, HABITS_STORE_FILE)
                    .map_err(|e| e.refusal(language))?;
                let Some(json) = read.json else {
                    return Ok(());
                };
                #[derive(serde::Serialize, serde::Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct RawHabitsFile {
                    #[serde(default)]
                    habits: Vec<JsonValue>,
                    #[serde(default, skip_serializing_if = "Vec::is_empty")]
                    deleted_ids: Vec<JsonValue>,
                }
                let (mut file, kept_file): (RawHabitsFile, _) =
                    understand_store(HABITS_STORE_FILE, &json, &["habits"])
                        .map_err(|e| e.refusal(language))?;
                let mut by_name: HashMap<String, Vec<(usize, std::collections::BTreeSet<String>)>> =
                    HashMap::new();
                for (idx, h) in file.habits.iter().enumerate() {
                    if let Some(name) = h.get("name").and_then(JsonValue::as_str) {
                        let (key, tags) = habit_check_identity(name);
                        by_name.entry(key).or_default().push((idx, tags));
                    }
                }
                let former: HashSet<(String, std::collections::BTreeSet<String>)> = file
                    .deleted_ids
                    .iter()
                    .filter_map(JsonValue::as_str)
                    .filter_map(|entry| entry.strip_prefix("renamed:"))
                    .map(habit_check_identity)
                    .collect();
                let owner_of = |text: &str| -> Option<usize> {
                    let id = habit_check_identity(text);
                    let habits = by_name.get(&id.0)?;
                    habits
                        .iter()
                        .find(|(_, own)| *own == id.1)
                        .or_else(|| habits.first().filter(|_| !former.contains(&id)))
                        .map(|(idx, _)| *idx)
                };
                let mut sibling_by_owner: HashMap<usize, u8> = HashMap::new();
                for (text, rank) in &sibling_checks {
                    if let Some(idx) = owner_of(text) {
                        sibling_by_owner
                            .entry(idx)
                            .and_modify(|prev| *prev = (*prev).max(*rank))
                            .or_insert(*rank);
                    }
                }
                let moved_by_owner: Option<HashMap<usize, u8>> =
                    moved_checks.as_ref().map(|list| {
                        let mut map: HashMap<usize, u8> = HashMap::new();
                        for (text, rank) in list {
                            if let Some(idx) = owner_of(text) {
                                map.entry(idx)
                                    .and_modify(|prev| *prev = (*prev).max(*rank))
                                    .or_insert(*rank);
                            }
                        }
                        map
                    });
                let mut changed = false;
                for (idx, habit_val) in file.habits.iter_mut().enumerate() {
                    let Some(obj) = habit_val.as_object_mut() else {
                        continue;
                    };
                    let mut completed = read_iso_date_array(obj.get("completedDates"));
                    let mut skipped = read_iso_date_array(obj.get("skippedDates"));
                    let mut open_dates = read_day_set(obj.get("openDates"));
                    let mut cleared_dates = read_day_set(obj.get("clearedDates"));
                    let mut journal_dates = read_day_set(obj.get("journalDates"));

                    let had_old_journal = journal_dates.contains(&old_iso);
                    let old_state = if completed.contains(&old_iso) {
                        2
                    } else if skipped.contains(&old_iso) {
                        1
                    } else {
                        0
                    };
                    let sibling_state = sibling_by_owner.get(&idx).copied();
                    let before = (
                        completed.clone(),
                        skipped.clone(),
                        open_dates.clone(),
                        cleared_dates.clone(),
                        journal_dates.clone(),
                    );

                    let apply_state = |day: &str,
                                       state: u8,
                                       completed: &mut std::collections::BTreeSet<String>,
                                       skipped: &mut std::collections::BTreeSet<String>,
                                       open_dates: &mut std::collections::BTreeSet<String>,
                                       cleared_dates: &mut std::collections::BTreeSet<String>,
                                       journal_dates: &mut std::collections::BTreeSet<String>| {
                        let is_done = completed.contains(day);
                        let is_taken = match state {
                            0 => !is_done && !skipped.contains(day),
                            1 => !is_done,
                            _ => true,
                        };
                        if !is_taken {
                            return;
                        }
                        completed.remove(day);
                        skipped.remove(day);
                        open_dates.remove(day);
                        cleared_dates.remove(day);
                        journal_dates.remove(day);
                        match state {
                            2 => {
                                completed.insert(day.to_string());
                                journal_dates.insert(day.to_string());
                            }
                            1 => {
                                skipped.insert(day.to_string());
                                journal_dates.insert(day.to_string());
                            }
                            _ => {
                                open_dates.insert(day.to_string());
                            }
                        }
                    };

                    if let Some(moved_map) = &moved_by_owner {
                        if other_encrypted_on_old {
                            journal_dates.remove(&old_iso);
                            open_dates.remove(&old_iso);
                        } else {
                            if journal_dates.remove(&old_iso) {
                                completed.remove(&old_iso);
                                skipped.remove(&old_iso);
                            }
                            open_dates.remove(&old_iso);
                            if let Some(s) = sibling_state {
                                apply_state(
                                    &old_iso,
                                    s,
                                    &mut completed,
                                    &mut skipped,
                                    &mut open_dates,
                                    &mut cleared_dates,
                                    &mut journal_dates,
                                );
                            }
                        }
                        if let Some(s) = moved_map.get(&idx).copied() {
                            apply_state(
                                &new_iso,
                                s,
                                &mut completed,
                                &mut skipped,
                                &mut open_dates,
                                &mut cleared_dates,
                                &mut journal_dates,
                            );
                        }
                    } else if had_old_journal {
                        journal_dates.remove(&old_iso);
                        completed.remove(&old_iso);
                        skipped.remove(&old_iso);
                        open_dates.remove(&old_iso);
                        if let Some(s) = sibling_state {
                            apply_state(
                                &old_iso,
                                s,
                                &mut completed,
                                &mut skipped,
                                &mut open_dates,
                                &mut cleared_dates,
                                &mut journal_dates,
                            );
                        } else if old_state > 0 {
                            apply_state(
                                &new_iso,
                                old_state,
                                &mut completed,
                                &mut skipped,
                                &mut open_dates,
                                &mut cleared_dates,
                                &mut journal_dates,
                            );
                        }
                    } else {
                        open_dates.remove(&old_iso);
                    }

                    if (
                        completed.clone(),
                        skipped.clone(),
                        open_dates.clone(),
                        cleared_dates.clone(),
                        journal_dates.clone(),
                    ) != before
                    {
                        obj.insert("completedDates".into(), write_iso_date_array(&completed));
                        obj.insert("skippedDates".into(), write_iso_date_array(&skipped));
                        match write_day_set(&open_dates) {
                            Some(v) => {
                                obj.insert("openDates".into(), v);
                            }
                            None => {
                                obj.remove("openDates");
                            }
                        }
                        match write_day_set(&cleared_dates) {
                            Some(v) => {
                                obj.insert("clearedDates".into(), v);
                            }
                            None => {
                                obj.remove("clearedDates");
                            }
                        }
                        match write_day_set(&journal_dates) {
                            Some(v) => {
                                obj.insert("journalDates".into(), v);
                            }
                            None => {
                                obj.remove("journalDates");
                            }
                        }
                        changed = true;
                    }
                }
                if changed {
                    write_store(
                        fs,
                        &vault_root,
                        HABITS_STORE_FILE,
                        Some(&read.mark),
                        &written(&file, &kept_file),
                        language,
                    )?;
                }
                Ok(())
            });
            open.sync_events();
            return;
        }
    }
    open.sync_notes_gone(fs, &[old_path.to_string()]);
}

/// The state a note carries besides its file, moved from `old_path` to `new_path` after the
/// note was renamed or moved (`page.rename`, `page.move` and `page.write`'s title rename alike):
/// its favourite mark, its editor session, its comments, the security cache (an unlocked
/// `.mdenc` note, its remembered password and decrypted inline fragments), and the sessions of
/// the notes whose links the relocation rewrote. Nothing changes when the path stayed the same.
fn is_protected_folder_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let trash_lower = TRASH_FOLDER.to_ascii_lowercase();
    paths::is_ignored(path)
        || path.split('/').any(|seg| seg.starts_with('.'))
        || lower == trash_lower
        || lower.starts_with(&format!("{trash_lower}/"))
        || lower == ".brulion"
        || lower.starts_with(".brulion/")
        || lower == ".git"
        || lower.starts_with(".git/")
}

fn validate_no_symlink_components(
    fs: &dyn VaultFs,
    vault_root: &str,
    rel_path: &str,
) -> Result<(), RpcError> {
    let root = vault_root.trim_end_matches(['/', '\\']);
    let mut current = String::from(root);
    for seg in rel_path.split('/') {
        if seg.is_empty() {
            continue;
        }
        current.push('/');
        current.push_str(seg);
        if let Some(meta) = fs.metadata(&current)
            && meta.is_symlink
        {
            return Err(RpcError::invalid_params(format!(
                "Refusing operation through symlinked folder '{rel_path}'"
            )));
        }
    }
    Ok(())
}

fn validate_mutable_folder_source(
    fs: &dyn VaultFs,
    open: &mut OpenVault,
    raw: &str,
) -> Result<String, RpcError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(RpcError::invalid_params("Folder path cannot be empty"));
    }
    validate_relative_folder_input(trimmed)?;
    let norm = resolve_folder_path(trimmed, open.vault.config())?;
    if norm.is_empty() {
        return Err(RpcError::invalid_params(
            "Cannot modify the vault root folder",
        ));
    }
    if is_protected_folder_path(&norm) {
        return Err(RpcError::invalid_params(format!(
            "Cannot modify protected directory '{norm}'"
        )));
    }
    let root = open.vault.root_path().to_string();
    validate_no_symlink_components(fs, &root, &norm)?;
    let spelled = open.vault.existing_case(&norm);
    if is_protected_folder_path(&spelled) {
        return Err(RpcError::invalid_params(format!(
            "Cannot modify protected directory '{spelled}'"
        )));
    }
    validate_no_symlink_components(fs, &root, &spelled)?;
    match open.vault.stat(&spelled) {
        None => Err(RpcError::not_found(format!("Folder not found: {spelled}"))),
        Some(st) if !st.is_dir => Err(RpcError::invalid_params(format!(
            "Path is not a folder: '{spelled}'"
        ))),
        Some(_) => Ok(spelled),
    }
}

fn tab_references_prefix(tab: &TabItem, prefix: &str) -> bool {
    tab.target
        .page_id
        .as_deref()
        .is_some_and(|p| p.starts_with(prefix))
        || tab
            .target
            .canvas_id
            .as_deref()
            .is_some_and(|p| p.starts_with(prefix))
        || tab
            .target
            .base_id
            .as_deref()
            .is_some_and(|p| p.starts_with(prefix))
        || tab
            .target
            .file_path
            .as_deref()
            .is_some_and(|p| p.starts_with(prefix))
}

fn migrate_relocated_page_state(
    open: &mut OpenVault,
    sessions: &mut HashMap<String, PageEditorSession>,
    security: &mut SecurityState,
    tz: &TimeZone,
    old_path: &str,
    new_path: &str,
    rewritten: &[String],
) {
    if new_path != old_path {
        if open.favorites.remove(old_path) {
            save_favorite(&mut open.vault, old_path, false);
            save_favorite(&mut open.vault, new_path, true);
            open.favorites.insert(new_path.to_string());
        }
        if let Some(session) = sessions.remove(old_path) {
            sessions.insert(new_path.to_string(), session);
        }
        follow_comment_rename(&mut open.vault, old_path, new_path, tz);
        security.renamed(old_path, new_path);
    }
    // Re-sync any pages whose links were rewritten by `relocate`.
    for rewritten_path in rewritten {
        if let Some(session) = sessions.get_mut(rewritten_path)
            && let Some(updated_text) = open.vault.read_text(rewritten_path)
        {
            session.sync_from_source(&updated_text);
        }
    }
}

/// After `encryption.encryptNote` wrote `encrypted` and deleted `plain`: no plaintext copy of the
/// note stays on this device (docs/SYNC-ENCRYPTION.md, "Encrypting a note: history and comments").
///
/// * The version history's snapshots of `plain` (each earlier save, and the one taken as the file
///   was deleted) are purged: `history.list`/`history.read` of the old path find nothing.
/// * The note's comments follow it to `encrypted`, as on a rename (comments on `.mdenc` notes are
///   plaintext sidecars by design, written by their author), but lose their `quote` — the one
///   field that copies the note's own text — and the history of each such comment file, which
///   held the quote too, is purged.
fn purge_plaintext_traces(vault: &mut Vault, plain: &str, encrypted: &str, tz: &TimeZone) {
    let comment_ids: Vec<String> = {
        let mut store = brulion_comments::CommentStore::new(&mut *vault, tz.clone());
        store
            .all()
            .into_iter()
            .filter(|c| c.note == plain)
            .map(|c| c.id)
            .collect()
    };
    if !comment_ids.is_empty() {
        follow_comment_rename(vault, plain, encrypted, tz);
    }
    for id in &comment_ids {
        let file = brulion_comments::comment_file(id);
        if let Some(raw) = vault.read_text(&file)
            && let Some(stripped) = strip_frontmatter_key(&raw, "quote")
            && !vault.write_text(&file, &stripped, ChangeSource::User)
        {
            log::warn!(
                "cannot drop the quote of comment {id}: {}",
                vault.error_string()
            );
        }
    }
    purge_page_history(vault, plain);
    if let Some(history) = vault.history().cloned() {
        for id in &comment_ids {
            history.remove(&brulion_comments::comment_file(id));
        }
    }
}

/// Deletes every snapshot of `page` from this device's version history (nothing without one).
fn purge_page_history(vault: &Vault, page: &str) {
    if let Some(history) = vault.history()
        && !history.remove(page)
    {
        log::warn!("cannot purge the version history of {page}");
    }
}

/// `text` without its frontmatter's `key:` lines (any case), or `None` when it has none.
/// Every other byte, line endings included, stays as it was.
fn strip_frontmatter_key(text: &str, key: &str) -> Option<String> {
    let first_end = text.find('\n')?;
    if text[..first_end].trim_end_matches('\r') != "---" {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    out.push_str(&text[..=first_end]);
    let mut at = first_end + 1;
    let mut removed = false;
    while at < text.len() {
        let end = text[at..].find('\n').map_or(text.len(), |i| at + i + 1);
        let line = &text[at..end];
        let trimmed = line.trim();
        if trimmed == "---" {
            out.push_str(&text[at..]);
            return removed.then_some(out);
        }
        let named = trimmed
            .split_once(':')
            .is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case(key));
        if named {
            removed = true;
        } else {
            out.push_str(line);
        }
        at = end;
    }
    None
}

/// The paths (and old paths of renames) the vault's events report changed.
fn changed_paths(events: &[brulion_vault::VaultEvent]) -> HashSet<String> {
    events
        .iter()
        .filter_map(|e| match e {
            brulion_vault::VaultEvent::Changed { changes, .. } => Some(changes),
            _ => None,
        })
        .flatten()
        .flat_map(|c| [c.path.clone(), c.old_path.clone()])
        .filter(|p| !p.is_empty())
        .collect()
}

fn clean_root_path(path: &str) -> Result<String, RpcError> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err(RpcError::invalid_params("Vault path cannot be empty"));
    }
    let clean = brulion_qt::clean_path(&trimmed.replace('\\', "/"));
    if clean.is_empty() {
        return Err(RpcError::invalid_params("Vault path cannot be empty"));
    }
    Ok(clean)
}

pub(crate) fn same_root_path(a: &str, b: &str) -> bool {
    let a = a.trim().trim_end_matches('/');
    let b = b.trim().trim_end_matches('/');
    if cfg!(windows) {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

fn is_same_or_ancestor_path(candidate: &str, protected: &str) -> bool {
    let c = candidate.trim().trim_end_matches('/');
    let p = protected.trim().trim_end_matches('/');
    if c.is_empty() || p.is_empty() {
        return false;
    }
    if same_root_path(c, p) {
        return true;
    }
    let prefix = format!("{c}/");
    if cfg!(windows) {
        p.len() > prefix.len() && p[..prefix.len()].eq_ignore_ascii_case(&prefix)
    } else {
        p.starts_with(&prefix)
    }
}

fn is_dangerous_delete_root(clean: &str) -> bool {
    let trimmed = clean.trim().trim_end_matches('/');
    if trimmed.is_empty() || trimmed == "/" || trimmed == "~" || trimmed == "." || trimmed == ".." {
        return true;
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    const FORBIDDEN: &[&str] = &[
        "/home",
        "/users",
        "/root",
        "/tmp",
        "/var",
        "/var/tmp",
        "/etc",
        "/usr",
        "/bin",
        "/sbin",
        "/lib",
        "/opt",
        "/sys",
        "/proc",
        "/dev",
        "/system",
        "/applications",
        "/library",
        "/storage",
        "/storage/emulated",
        "/storage/emulated/0",
        "/sdcard",
        "/data",
        "/data/user",
        "/data/user/0",
        "/data/data",
    ];
    if FORBIDDEN.contains(&lower.as_str()) {
        return true;
    }
    if let Some(rest) = lower
        .strip_prefix("/home/")
        .or_else(|| lower.strip_prefix("/users/"))
        && !rest.contains('/')
    {
        return true;
    }
    if lower.len() > 9
        && lower.as_bytes()[1] == b':'
        && let Some(rest) = lower[2..].strip_prefix("/users/")
        && !rest.contains('/')
    {
        return true;
    }
    false
}

/// The text of the note at `path` for an edit that writes it back; a file that is not UTF-8 or
/// cannot be read is refused ([`crate::unwritten::read_utf8_for_edit`]).
fn read_utf8_for_edit(vault: &mut Vault, path: &str) -> Result<String, RpcError> {
    crate::unwritten::read_utf8_for_edit(vault, path)?
        .ok_or_else(|| RpcError::not_found(format!("Page not found: {path}")))
}

fn normalize_page_id(raw: &str) -> Result<String, RpcError> {
    let norm = paths::normalize(raw.trim());
    if norm.is_empty() {
        return Err(RpcError::invalid_params("pageId cannot be empty"));
    }
    Ok(norm)
}

fn parse_json<T: DeserializeOwned>(value: JsonValue) -> Result<T, RpcError> {
    serde_json::from_value(value)
        .map_err(|e| RpcError::invalid_params(format!("Invalid RPC params: {e}")))
}

/// Reads the params of method `M` (its [`RpcMethod::Params`]) for the request named `method`.
fn parse_params<M: RpcMethod>(method: &str, value: JsonValue) -> Result<M::Params, RpcError> {
    debug_assert_eq!(
        method,
        M::NAME,
        "the dispatcher arm uses another method's types"
    );
    parse_json(value)
}

/// [`parse_params`], taking a missing (`null`) params as an empty object.
fn parse_optional_params<M: RpcMethod>(
    method: &str,
    value: JsonValue,
) -> Result<M::Params, RpcError> {
    let normalized = if value.is_null() {
        JsonValue::Object(serde_json::Map::new())
    } else {
        value
    };
    parse_params::<M>(method, normalized)
}

/// Writes the result of method `M` (its [`RpcMethod::Result`]) for the request named `method`.
/// RPC methods allowed while App Lock is engaged (strictly lock-screen rendering, unlock, and
/// safe read-only shell bootstrap; all vault/data/settings mutation RPCs are rejected).
/// `widgets.snapshot` is answered only when the locked form is asked for, which holds no task, day
/// or note: with it the widgets of the home screen stop showing the notebook.
fn is_rpc_allowed_while_locked(method: &str) -> bool {
    matches!(
        method,
        "lock.status"
            | "lock.unlock"
            | "lock.lock"
            | "lock.activity"
            | "app.bootstrap"
            | "theme.getCssVariables"
            | "settings.get"
            | "vault.status"
            | "widgets.snapshot"
    )
}

fn locked_error() -> RpcError {
    RpcError::locked(
        "Application is locked. Unlock before accessing vault data or changing settings.",
    )
}

fn reply<M: RpcMethod>(method: &str, value: M::Result) -> Result<JsonValue, RpcError> {
    debug_assert_eq!(
        method,
        M::NAME,
        "the dispatcher arm uses another method's types"
    );
    serde_json::to_value(value)
        .map_err(|e| RpcError::internal(format!("Failed to encode RPC result: {e}")))
}

fn default_journal_tab(language: UiLanguage) -> TabItem {
    TabItem {
        id: "tab-journal".to_string(),
        title: destination_label(DestinationKind::Journal, language),
        target: NavigateTarget::destination(DestinationKind::Journal),
        pinned: None,
    }
}

fn destination_label(dest: DestinationKind, language: UiLanguage) -> String {
    match (dest, language) {
        (DestinationKind::Journal, UiLanguage::Pl) => "Dziennik",
        (DestinationKind::Journal, UiLanguage::En) => "Journal",
        (DestinationKind::Journal, UiLanguage::De) => "Tagebuch",
        (DestinationKind::Calendar, UiLanguage::Pl) => "Kalendarz",
        (DestinationKind::Calendar, UiLanguage::En) => "Calendar",
        (DestinationKind::Calendar, UiLanguage::De) => "Kalender",
        (DestinationKind::Tasks, UiLanguage::Pl) => "Zadania",
        (DestinationKind::Tasks, UiLanguage::En) => "Tasks",
        (DestinationKind::Tasks, UiLanguage::De) => "Aufgaben",
        (DestinationKind::Flashcards, UiLanguage::Pl) => "Fiszki",
        (DestinationKind::Flashcards, UiLanguage::En) => "Flashcards",
        (DestinationKind::Flashcards, UiLanguage::De) => "Lernkarten",
        (DestinationKind::Habits, UiLanguage::Pl) => "Nawyki",
        (DestinationKind::Habits, UiLanguage::En) => "Habits",
        (DestinationKind::Habits, UiLanguage::De) => "Gewohnheiten",
        (DestinationKind::Gym, UiLanguage::Pl) => "Siłownia",
        (DestinationKind::Gym, UiLanguage::En) => "Gym",
        (DestinationKind::Gym, UiLanguage::De) => "Training",
        (DestinationKind::Canvas, UiLanguage::Pl) => "Tablica",
        (DestinationKind::Canvas, UiLanguage::En) => "Canvas",
        (DestinationKind::Canvas, UiLanguage::De) => "Canvas",
        (DestinationKind::Bases, UiLanguage::Pl) => "Bazy",
        (DestinationKind::Bases, UiLanguage::En) => "Bases",
        (DestinationKind::Bases, UiLanguage::De) => "Bases",
        (DestinationKind::AllPages, UiLanguage::Pl) => "Wszystkie strony",
        (DestinationKind::AllPages, UiLanguage::En) => "All Pages",
        (DestinationKind::AllPages, UiLanguage::De) => "Alle Seiten",
        (DestinationKind::Tags, UiLanguage::Pl) => "Tagi",
        (DestinationKind::Tags, UiLanguage::En) => "Tags",
        (DestinationKind::Tags, UiLanguage::De) => "Tags",
        (DestinationKind::Graph, UiLanguage::Pl) => "Graf",
        (DestinationKind::Graph, UiLanguage::En) => "Graph",
        (DestinationKind::Graph, UiLanguage::De) => "Graph",
        (DestinationKind::Search, UiLanguage::Pl) => "Szukaj",
        (DestinationKind::Search, UiLanguage::En) => "Search",
        (DestinationKind::Search, UiLanguage::De) => "Suche",
        (DestinationKind::Attachments, UiLanguage::Pl) => "Załączniki",
        (DestinationKind::Attachments, UiLanguage::En) => "Attachments",
        (DestinationKind::Attachments, UiLanguage::De) => "Anhänge",
        (DestinationKind::Agents, UiLanguage::Pl) => "Agenci",
        (DestinationKind::Agents, UiLanguage::En) => "Agents",
        (DestinationKind::Agents, UiLanguage::De) => "Agenten",
        (DestinationKind::Projects, UiLanguage::Pl) => "Projekty",
        (DestinationKind::Projects, UiLanguage::En) => "Projects",
        (DestinationKind::Projects, UiLanguage::De) => "Projekte",
        (DestinationKind::Extensions, UiLanguage::Pl) => "Rozszerzenia",
        (DestinationKind::Extensions, UiLanguage::En) => "Extensions",
        (DestinationKind::Extensions, UiLanguage::De) => "Erweiterungen",
        (DestinationKind::Settings, UiLanguage::Pl) => "Ustawienia",
        (DestinationKind::Settings, UiLanguage::En) => "Settings",
        (DestinationKind::Settings, UiLanguage::De) => "Einstellungen",
        (DestinationKind::Page, UiLanguage::Pl) => "Strona",
        (DestinationKind::Page, UiLanguage::En) => "Page",
        (DestinationKind::Page, UiLanguage::De) => "Seite",
        (DestinationKind::Pdf, UiLanguage::Pl) => "PDF",
        (DestinationKind::Pdf, UiLanguage::En) => "PDF",
        (DestinationKind::Pdf, UiLanguage::De) => "PDF",
        (DestinationKind::WebViewer, UiLanguage::Pl) => "Przeglądarka WWW",
        (DestinationKind::WebViewer, UiLanguage::En) => "Web Viewer",
        (DestinationKind::WebViewer, UiLanguage::De) => "Web-Viewer",
        (DestinationKind::Extension, UiLanguage::Pl) => "Rozszerzenie",
        (DestinationKind::Extension, UiLanguage::En) => "Extension",
        (DestinationKind::Extension, UiLanguage::De) => "Erweiterung",
    }
    .to_string()
}

fn same_target(a: &NavigateTarget, b: &NavigateTarget) -> bool {
    a.destination == b.destination
        && a.page_id == b.page_id
        && a.thread_id == b.thread_id
        && a.project == b.project
        && a.tag == b.tag
        && a.date == b.date
        && a.canvas_id == b.canvas_id
        && a.base_id == b.base_id
        && a.file_path == b.file_path
        && a.url == b.url
        && a.extension_id == b.extension_id
        && a.view_id == b.view_id
}

/// The toast of a sync that found `count` conflict copies, with the plural form `language` needs:
/// Polish has one / few / many (1 konflikt, 2–4 and 22–24 konflikty, 5–21 konfliktów), English and
/// German one / other.
fn conflicts_detected_message(language: UiLanguage, count: usize) -> String {
    match language {
        UiLanguage::Pl => {
            let noun = brulion_dates::polish_plural(
                i64::try_from(count).unwrap_or(i64::MAX),
                "konflikt",
                "konflikty",
                "konfliktów",
            );
            format!("Wykryto {count} {noun}")
        }
        UiLanguage::En => {
            let noun = if count == 1 { "conflict" } else { "conflicts" };
            format!("Detected {count} {noun}")
        }
        UiLanguage::De => {
            let noun = if count == 1 { "Konflikt" } else { "Konflikte" };
            format!("{count} {noun} erkannt")
        }
    }
}

#[cfg(test)]
mod agent_thread_sync_tests {
    use super::*;
    use brulion_host::testing::FixedClock;
    use brulion_vault::MemFs;
    use serde_json::json;

    const VAULT: &str = "/notatnik";

    fn shell_over(fs: &MemFs) -> AppShell {
        let clock = Arc::new(FixedClock::new(
            jiff::civil::date(2026, 12, 7).at(14, 0, 0, 0),
            1_796_652_000_000,
        ));
        AppShell::new(
            Arc::new(fs.clone()),
            clock,
            ShellConfig {
                language: UiLanguage::Pl,
                vault_path: Some(VAULT.to_string()),
                ..ShellConfig::default()
            },
        )
    }

    fn thread(title: &str, texts: &[&str]) -> String {
        json!({
            "id": "wątek-z-telefonu",
            "title": title,
            "project": "Notatki",
            "model": "Brulion AI",
            "mode": "notes",
            "state": "idle",
            "updatedAgo": "12:00",
            "changedFilesCount": 0,
            "updatedAtMs": 1_700_000_000_000_i64,
            "messages": texts
                .iter()
                .enumerate()
                .map(|(i, text)| json!({ "id": format!("m{i}"), "role": "user", "text": text, "timestamp": "12:00" }))
                .collect::<Vec<_>>(),
        })
        .to_string()
    }

    fn listed(shell: &mut AppShell) -> Vec<AgentThread> {
        let list: AgentsListResult =
            serde_json::from_value(shell.handle_rpc("agents.list", json!({})).unwrap()).unwrap();
        list.threads
    }

    fn statuses(shell: &mut AppShell) -> Vec<String> {
        shell
            .drain_events()
            .into_iter()
            .filter_map(|event| match event {
                ShellEvent::AgentStatus { thread_id, .. } => Some(thread_id),
                _ => None,
            })
            .collect()
    }

    /// Writes `.brulion/chats/wątek-z-telefonu.json` through the open notebook's vault as `source`,
    /// then handles a request whose handler follows the vault's events (`page.write`).
    fn write_through_vault(shell: &mut AppShell, content: &str, source: ChangeSource) {
        let open = shell.open.as_mut().unwrap();
        assert!(
            open.vault
                .write_text(".brulion/chats/wątek-z-telefonu.json", content, source)
        );
        shell
            .handle_rpc(
                "page.write",
                json!({ "pageId": "Notatka.md", "content": "Żółta notatka\n" }),
            )
            .unwrap();
    }

    #[test]
    fn a_thread_a_sync_writes_through_the_vault_is_followed_after_the_request() {
        let fs = MemFs::new();
        fs.mkdir_p(VAULT);
        assert!(fs.write_file(&format!("{VAULT}/Notatka.md"), "Notatka\n".as_bytes(), None));
        let mut shell = shell_over(&fs);
        assert!(listed(&mut shell).is_empty());
        shell.drain_events();

        write_through_vault(
            &mut shell,
            &thread("Wątek z telefonu — ąćęłńóśźż", &["Cześć, żółwiu"]),
            ChangeSource::Sync,
        );
        assert_eq!(statuses(&mut shell), vec!["wątek-z-telefonu".to_string()]);
        let threads = listed(&mut shell);
        assert_eq!(threads.len(), 1, "{threads:?}");
        assert_eq!(threads[0].title, "Wątek z telefonu — ąćęłńóśźż");

        // The next revision the sync brings shows too.
        write_through_vault(
            &mut shell,
            &thread(
                "Wątek z telefonu — ąćęłńóśźż",
                &["Cześć, żółwiu", "Gęślą jaźń"],
            ),
            ChangeSource::External,
        );
        assert_eq!(statuses(&mut shell), vec!["wątek-z-telefonu".to_string()]);
        let threads = listed(&mut shell);
        assert_eq!(threads[0].messages.len(), 2);
        assert_eq!(threads[0].messages[1].text, "Gęślą jaźń");

        // A request that changes no thread tells nothing about threads.
        shell
            .handle_rpc(
                "page.write",
                json!({ "pageId": "Notatka.md", "content": "Inna treść\n" }),
            )
            .unwrap();
        assert!(statuses(&mut shell).is_empty());
    }
}

#[cfg(test)]
mod encrypt_inline_range_tests {
    use super::exact_utf16_to_byte_offset;

    #[test]
    fn exact_utf16_offsets_map_only_to_character_boundaries() {
        let text = "🔐 Łódź";
        assert_eq!(exact_utf16_to_byte_offset(text, 0), Some(0));
        assert_eq!(exact_utf16_to_byte_offset(text, 1), None, "inside 🔐");
        assert_eq!(exact_utf16_to_byte_offset(text, 2), Some(4));
        assert_eq!(exact_utf16_to_byte_offset(text, 3), Some(5));
        assert_eq!(exact_utf16_to_byte_offset(text, 4), Some(7), "after Ł");
        assert_eq!(exact_utf16_to_byte_offset(text, 7), Some(text.len()));
        assert_eq!(exact_utf16_to_byte_offset(text, 8), None, "past the end");
        assert_eq!(exact_utf16_to_byte_offset("", 0), Some(0));
        assert_eq!(exact_utf16_to_byte_offset("", 1), None);
    }
}

#[cfg(test)]
mod conflict_toast_tests {
    use super::*;

    #[test]
    fn polish_conflict_toast_has_one_few_and_many_forms() {
        let expected = [
            (1, "Wykryto 1 konflikt"),
            (2, "Wykryto 2 konflikty"),
            (4, "Wykryto 4 konflikty"),
            (5, "Wykryto 5 konfliktów"),
            (12, "Wykryto 12 konfliktów"),
            (14, "Wykryto 14 konfliktów"),
            (22, "Wykryto 22 konflikty"),
            (24, "Wykryto 24 konflikty"),
            (25, "Wykryto 25 konfliktów"),
            (112, "Wykryto 112 konfliktów"),
        ];
        for (count, text) in expected {
            assert_eq!(conflicts_detected_message(UiLanguage::Pl, count), text);
        }
    }

    #[test]
    fn english_and_german_conflict_toasts_have_one_and_other_forms() {
        for (count, en, de) in [
            (1, "Detected 1 conflict", "1 Konflikt erkannt"),
            (2, "Detected 2 conflicts", "2 Konflikte erkannt"),
            (5, "Detected 5 conflicts", "5 Konflikte erkannt"),
            (12, "Detected 12 conflicts", "12 Konflikte erkannt"),
            (22, "Detected 22 conflicts", "22 Konflikte erkannt"),
        ] {
            assert_eq!(conflicts_detected_message(UiLanguage::En, count), en);
            assert_eq!(conflicts_detected_message(UiLanguage::De, count), de);
        }
    }
}

#[cfg(test)]
mod tests {
    use brulion_host::testing::FixedClock;
    use brulion_vault::MemFs;
    use jiff::civil::date;
    use serde_json::json;

    use super::*;
    use crate::protocol::{HistoryListResult, ReplaceApplyResult};

    /// A replace of more text than the app keeps in memory: everything is written, no Undo is
    /// offered (nor the one of the replace before it), and the History has the old versions.
    #[test]
    fn a_replace_over_the_limit_offers_no_undo_and_leaves_the_old_texts_in_the_history() {
        let fs = MemFs::new();
        fs.mkdir_p("/v");
        let notes = ["Pierwsza.md", "Druga.md", "Trzecia.md"];
        for note in notes {
            fs.write_file(&format!("/v/{note}"), "- kot: źdźbło\n".as_bytes(), None);
        }
        let mut shell = AppShell::new(
            Arc::new(fs.clone()),
            Arc::new(FixedClock::new(
                date(2026, 12, 22).at(9, 0, 0, 0),
                1_797_930_000_000,
            )),
            ShellConfig {
                vault_path: Some("/v".to_owned()),
                time_zone: TimeZone::UTC,
                ..ShellConfig::default()
            },
        );
        let replace = |shell: &mut AppShell, find: &str, with: &str| -> ReplaceApplyResult {
            let answer = shell
                .handle_rpc("replace.apply", json!({ "find": find, "replace": with }))
                .expect("replace.apply");
            serde_json::from_value(answer).expect("a result")
        };
        let texts = |a: &str, b: &str| {
            notes.len() * (format!("- {a}: źdźbło\n").len() + format!("- {b}: źdźbło\n").len())
        };
        shell.replace_undo_limit = texts("kot", "jeż");
        let fits = replace(&mut shell, "kot", "jeż");
        assert_eq!(fits.modified_pages, 3);
        let token = fits.undo_token.expect("an undo at the limit");

        shell.replace_undo_limit = texts("jeż", "ryś") - 1;
        let over = replace(&mut shell, "jeż", "ryś");
        assert_eq!((over.modified_pages, over.undo_token), (3, None));
        assert!(over.changed.is_empty() && over.failed.is_empty());
        for note in notes {
            let text = fs.file(&format!("/v/{note}")).expect("the note");
            assert_eq!(text, "- ryś: źdźbło\n".as_bytes(), "{note}");
            let answer = shell
                .handle_rpc("history.list", json!({ "pageId": note }))
                .expect("history.list");
            let history: HistoryListResult = serde_json::from_value(answer).expect("a list");
            let versions: Vec<String> = history
                .entries
                .iter()
                .map(|entry| {
                    let params = json!({ "pageId": note, "snapshotId": entry.id });
                    let read = shell
                        .handle_rpc("history.read", params)
                        .expect("history.read");
                    read["content"].as_str().expect("content").to_owned()
                })
                .collect();
            assert!(
                versions.contains(&"- jeż: źdźbło\n".to_owned()),
                "{note}: {versions:?}"
            );
        }
        let gone = shell
            .handle_rpc("replace.undo", json!({ "token": token }))
            .expect_err("the replace before the last one");
        assert_eq!(gone.code, "not_found");
    }

    /// A command of an item in a block's menu gets that block (`ctx.block`): the Gym's `tidy`
    /// rewrites the line the menu was opened on, read with the line the editor's blocks carry;
    /// the same command from the palette (no block) changes nothing.
    #[test]
    fn a_block_items_command_gets_the_block_it_was_used_on() {
        let fs = MemFs::new();
        fs.mkdir_p("/v");
        let before = "# Linie\n\n- [[Przysiad]] 100kg 3x5\n- dalej\n";
        fs.write_file("/v/Linie.md", before.as_bytes(), None);
        let mut shell = AppShell::new(
            Arc::new(fs.clone()),
            Arc::new(FixedClock::new(
                date(2026, 12, 22).at(9, 0, 0, 0),
                1_797_930_000_000,
            )),
            ShellConfig {
                vault_path: Some("/v".to_owned()),
                time_zone: TimeZone::UTC,
                ..ShellConfig::default()
            },
        );
        let page: crate::protocol::PageDetail = serde_json::from_value(
            shell
                .handle_rpc("page.read", json!({ "pageId": "Linie.md" }))
                .expect("page.read"),
        )
        .expect("a page");
        let line = page
            .blocks
            .iter()
            .find(|b| b.text.contains("Przysiad"))
            .and_then(|b| b.line)
            .expect("the block's line");
        let text =
            |fs: &MemFs| String::from_utf8(fs.file("/v/Linie.md").expect("the note")).unwrap();

        // From the palette there is no block: the Gym says to put the caret on a set.
        let palette = shell
            .handle_rpc(
                "extensions.runCommand",
                json!({ "extensionId": "silownia", "commandId": "tidy", "page": "Linie" }),
            )
            .expect("extensions.runCommand");
        assert_eq!(palette["ok"], true, "{palette}");
        assert_eq!(text(&fs), before);

        let context = crate::ext_command::CommandContext::for_item(
            "blockMenu",
            &crate::protocol::ExtensionActivateContributionParams {
                extension: "silownia".into(),
                id: "tidy".into(),
                slot: "blockMenu".into(),
                page_path: Some("Linie.md".into()),
                line: Some(i32::try_from(line).expect("a small line")),
                ..Default::default()
            },
        );
        let now = shell.clock.now_local();
        let ran = shell
            .run_extension_command("silownia", "tidy", &context, now, Vec::new())
            .expect("tidy");
        assert!(ran.ok, "{}", ran.message);
        assert_eq!(text(&fs), "# Linie\n\n- [[Przysiad]] 100 kg 3×5\n- dalej\n");
    }

    #[test]
    fn release_idle_memory_preserves_unsaved_editor_and_vault_state() {
        struct TempDictDir(std::path::PathBuf);
        impl Drop for TempDictDir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let dict_dir =
            std::env::temp_dir().join(format!("brulion-shell-mem-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dict_dir);
        std::fs::create_dir_all(&dict_dir).expect("create dict dir");
        let _cleanup = TempDictDir(dict_dir.clone());
        let aff = brulion_spell::encode_dictionary_text(
            "SET ISO8859-2\nTRY aąbcćdeęfghijklłmnńoópqrsśtuvwxyzźż\n",
            b"ISO8859-2",
        )
        .expect("encode aff");
        let dic = brulion_spell::encode_dictionary_text("3\nzażółć\ngęślą\njaźń\n", b"ISO8859-2")
            .expect("encode dic");
        std::fs::write(dict_dir.join("pl_PL.aff"), aff).expect("write pl_PL.aff");
        std::fs::write(dict_dir.join("pl_PL.dic"), dic).expect("write pl_PL.dic");

        let fs = Arc::new(MemFs::new());
        assert!(fs.create_dir_all("/v"));
        assert!(fs.write_file("/v/Draft.md", b"- original\n", None));
        let config = ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/v".to_owned()),
            spell_dictionary_dirs: vec![dict_dir.to_string_lossy().into_owned()],
            spell_enabled: Some(true),
            spell_languages: Some(vec!["pl".to_owned()]),
            ..ShellConfig::default()
        };
        let clock = Arc::new(brulion_host::testing::FixedClock::new(
            jiff::civil::date(2026, 12, 25).at(10, 0, 0, 0),
            1_798_192_800_000,
        ));
        let mut shell = AppShell::new(fs, clock, config);

        // Open a page and keep an unsaved block edit in its editor session.
        let opened = shell
            .handle_rpc("editor.open", json!({ "pageId": "Draft.md" }))
            .expect("editor.open");
        let first_block_id = opened["blocks"][0]["id"]
            .as_str()
            .expect("first block id")
            .to_owned();
        shell
            .handle_rpc(
                "editor.command",
                json!({
                    "pageId": "Draft.md",
                    "command": { "type": "updateBlock", "blockId": first_block_id, "text": "zażółć unsaved" }
                }),
            )
            .expect("editor.command updateBlock");

        // Trigger dictionary compilation from disk via spell.check.
        let before = shell
            .handle_rpc("spell.check", json!({ "text": "zażółć gęślą jaźń błedne" }))
            .expect("spell.check before release");
        assert_eq!(before["enabled"], true);

        let before_blocks = shell
            .handle_rpc("editor.blocks", json!({ "pageId": "Draft.md" }))
            .expect("editor.blocks before release");
        let before_vault = shell
            .handle_rpc("vault.status", json!({}))
            .expect("vault.status before release");
        let _ = shell.drain_events();

        let unloaded = shell.release_idle_memory();
        assert_eq!(unloaded, 1, "disk-backed pl_PL dictionary should unload");
        assert_eq!(
            shell.release_idle_memory(),
            0,
            "second release is a no-op once unloaded"
        );

        let after_blocks = shell
            .handle_rpc("editor.blocks", json!({ "pageId": "Draft.md" }))
            .expect("editor.blocks after release");
        let after_vault = shell
            .handle_rpc("vault.status", json!({}))
            .expect("vault.status after release");
        assert_eq!(after_blocks, before_blocks);
        assert_eq!(after_blocks["blocks"][0]["text"], "zażółć unsaved");
        assert_eq!(after_vault, before_vault);

        // Spell check transparently reloads the dictionary and keeps Polish diacritics accurate.
        let after = shell
            .handle_rpc("spell.check", json!({ "text": "zażółć gęślą jaźń błedne" }))
            .expect("spell.check after release");
        assert_eq!(after["enabled"], true);
        let words: Vec<&str> = after["marks"]
            .as_array()
            .expect("marks")
            .iter()
            .filter_map(|m| m["word"].as_str())
            .collect();
        assert_eq!(words, vec!["błedne"]);
    }
}
