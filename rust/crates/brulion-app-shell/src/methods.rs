//! The typed JSON-RPC method table: every method [`crate::AppShell::handle_rpc`] answers, with the
//! Rust type its params are read into and the type its result is written from.
//!
//! The dispatcher reads params through [`RpcMethod::Params`] and writes results through
//! [`RpcMethod::Result`] of the method's marker type in [`rpc_method`], so an entry here that
//! disagrees with the dispatcher does not compile; in debug builds the dispatcher also checks that
//! each arm uses the marker of its own method name (`tests/rpc_contract.rs` calls every method).
//! The frontend's `RpcMethods` table (`web/src/rpc/protocol.generated.ts`) is generated from this
//! table by `brulion-rpc-tsgen` (docs/TAURI.md, "The RPC contract").

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::protocol::*;

/// What every RPC payload type is besides `Serialize` and `Deserialize`: with the `schema`
/// feature, `schemars::JsonSchema` too (the generator's source), otherwise nothing.
#[cfg(feature = "schema")]
pub trait PayloadSchema: schemars::JsonSchema {}
#[cfg(feature = "schema")]
impl<T: schemars::JsonSchema> PayloadSchema for T {}

/// What every RPC payload type is besides `Serialize` and `Deserialize`: with the `schema`
/// feature, `schemars::JsonSchema` too (the generator's source), otherwise nothing.
#[cfg(not(feature = "schema"))]
pub trait PayloadSchema {}
#[cfg(not(feature = "schema"))]
impl<T> PayloadSchema for T {}

/// One JSON-RPC method: its wire name, the params Rust reads and the result Rust writes.
pub trait RpcMethod {
    /// The method's name on the wire, such as `"page.read"`.
    const NAME: &'static str;
    /// What the dispatcher deserializes the request's `params` into.
    type Params: DeserializeOwned + Serialize + PayloadSchema;
    /// What the dispatcher serializes into the response's `result`.
    type Result: Serialize + DeserializeOwned + PayloadSchema;
}

/// Visits every method of the table with its types (`brulion-rpc-tsgen`, the contract tests).
pub trait RpcMethodVisitor {
    /// Called once per method, in table order.
    fn visit<M: RpcMethod>(&mut self);
}

macro_rules! rpc_methods {
    ($($name:literal => $ident:ident($params:ty) -> $result:ty;)*) => {
        /// Marker types, one per RPC method, implementing [`RpcMethod`].
        pub mod rpc_method {
            $(
                #[doc = concat!("The `", $name, "` RPC method.")]
                #[derive(Debug, Clone, Copy)]
                pub enum $ident {}
            )*
        }

        $(
            impl RpcMethod for rpc_method::$ident {
                const NAME: &'static str = $name;
                type Params = $params;
                type Result = $result;
            }
        )*

        /// Every RPC method name [`crate::AppShell::handle_rpc`] answers, in table order.
        pub const RPC_METHODS: &[&str] = &[$($name),*];

        /// Calls `visitor` for every method of the table, in table order.
        pub fn visit_rpc_methods<V: RpcMethodVisitor>(visitor: &mut V) {
            $(visitor.visit::<rpc_method::$ident>();)*
        }
    };
}

rpc_methods! {
    "app.bootstrap" => AppBootstrap(NoParams) -> BootstrapResult;
    "theme.getCssVariables" => ThemeGetCssVariables(ThemeGetCssVariablesParams) -> ThemeResponse;
    "theme.setAppearance" => ThemeSetAppearance(AppearanceParams) -> ThemeResponse;
    "theme.resetLook" => ThemeResetLook(NoParams) -> ThemeResponse;
    "vault.open" => VaultOpen(VaultOpenParams) -> VaultStatus;
    "vault.create" => VaultCreate(VaultCreateParams) -> VaultStatus;
    "vault.close" => VaultClose(NoParams) -> VaultCloseResult;
    "vault.delete" => VaultDelete(VaultDeleteParams) -> VaultDeleteResult;
    "vault.openDocs" => VaultOpenDocs(VaultOpenDocsParams) -> VaultDocsResult;
    "vault.status" => VaultStatus(NoParams) -> VaultStatus;
    "tree.list" => TreeList(NoParams) -> TreeListResult;
    "folder.create" => FolderCreate(FolderCreateParams) -> FolderCreateResult;
    "folder.rename" => FolderRename(FolderRenameParams) -> FolderRelocateResult;
    "folder.move" => FolderMove(FolderMoveParams) -> FolderRelocateResult;
    "folder.delete" => FolderDelete(FolderDeleteParams) -> FolderDeleteResult;
    "journal.list" => JournalList(JournalListParams) -> JournalListResult;
    "journal.dayPage" => JournalDayPage(JournalDayPageParams) -> JournalDayPageResult;
    "page.read" => PageRead(PageIdParams) -> PageDetail;
    "page.write" => PageWrite(PageWriteParams) -> PageDetail;
    "page.append" => PageAppend(PageAppendParams) -> PageAppendResult;
    "page.unappend" => PageUnappend(PageAppendUndo) -> PageUnappendResult;
    "page.create" => PageCreate(PageCreateParams) -> PageDetail;
    "page.followLink" => PageFollowLink(PageFollowLinkParams) -> PageFollowLinkResult;
    "page.rename" => PageRename(PageRenameParams) -> PageDetail;
    "page.move" => PageMove(PageMoveParams) -> PageDetail;
    "page.delete" => PageDelete(PageIdParams) -> PageDeleteResult;
    "page.backlinks" => PageBacklinks(PageIdParams) -> PageBacklinksResult;
    "page.outline" => PageOutline(PageIdParams) -> PageOutlineResult;
    "page.richBlocks" => PageRichBlocks(PageIdParams) -> PageRichBlocksResult;
    "page.toggleFavorite" => PageToggleFavorite(PageIdParams) -> PageToggleFavoriteResult;
    "page.setProperty" => PageSetProperty(PageSetPropertyParams) -> PagePropertiesResult;
    "page.deleteProperty" => PageDeleteProperty(PageDeletePropertyParams) -> PagePropertiesResult;
    "editor.open" => EditorOpen(EditorOpenParams) -> EditorStateResult;
    "editor.blocks" => EditorBlocks(PageIdParams) -> EditorStateResult;
    "editor.command" => EditorCommand(EditorCommandParams) -> EditorStateResult;
    "tasks.list" => TasksList(TasksListParams) -> TasksListResult;
    "tasks.toggle" => TasksToggle(TasksToggleParams) -> TaskMutationResult;
    "tasks.add" => TasksAdd(TasksAddParams) -> TaskMutationResult;
    "tasks.update" => TasksUpdate(TasksUpdateParams) -> TaskMutationResult;
    "tasks.timeSummary" => TasksTimeSummary(TasksTimeSummaryParams) -> TasksTimeSummaryResult;
    "tasks.savedQueries" => TasksSavedQueries(NoParams) -> TasksSavedQueriesResult;
    "tasks.saveQuery" => TasksSaveQuery(TasksSaveQueryParams) -> TasksSavedQueriesResult;
    "tasks.deleteQuery" => TasksDeleteQuery(TasksDeleteQueryParams) -> TasksDeleteQueryResult;
    "calendar.range" => CalendarRange(CalendarRangeParams) -> CalendarRangeResult;
    "search.query" => SearchQuery(SearchQueryParams) -> SearchQueryResult;
    "tags.list" => TagsList(NoParams) -> TagsListResult;
    "graph.data" => GraphData(GraphDataParams) -> GraphDataResult;
    "commands.list" => CommandsList(CommandsListParams) -> CommandsListResult;
    "commands.run" => CommandsRun(CommandsRunParams) -> CommandRunResult;
    "tabs.state" => TabsState(NoParams) -> TabsState;
    "tabs.open" => TabsOpen(TabsOpenParams) -> TabsState;
    "tabs.close" => TabsClose(TabIdParams) -> TabsState;
    "tabs.select" => TabsSelect(TabIdParams) -> TabsState;
    "sync.status" => SyncStatus(NoParams) -> SyncStatus;
    "sync.trigger" => SyncTrigger(NoParams) -> SyncStatus;
    "agents.list" => AgentsList(NoParams) -> AgentsListResult;
    "agents.send" => AgentsSend(AgentsSendParams) -> AgentsSendResult;
    "agents.fork" => AgentsFork(AgentsForkParams) -> AgentsSendResult;
    "agents.rename" => AgentsRename(AgentsRenameParams) -> AgentsSendResult;
    "agents.delete" => AgentsDelete(AgentsDeleteParams) -> AgentsDeleteResult;
    "agents.recordTurn" => AgentsRecordTurn(AgentsRecordTurnParams) -> AgentsSendResult;
    "settings.get" => SettingsGet(NoParams) -> AppSettingsSnapshot;
    "settings.set" => SettingsSet(SettingsSetParams) -> AppSettingsSnapshot;
    "extensions.list" => ExtensionsList(NoParams) -> ExtensionsListResult;
    "extensions.toggle" => ExtensionsToggle(ExtensionsToggleParams) -> ExtensionsToggleResult;
    "extensions.runCommand" => ExtensionsRunCommand(ExtensionsRunCommandParams) -> ExtensionsRunCommandResult;
    "extensions.getSource" => ExtensionsGetSource(ExtensionIdParams) -> ExtensionSourceResult;
    "extensions.saveSource" => ExtensionsSaveSource(ExtensionSaveSourceParams) -> ExtensionSourceResult;
    "extensions.restoreBuiltIn" => ExtensionsRestoreBuiltIn(ExtensionIdParams) -> ExtensionSourceResult;
    "macros.list" => MacrosList(NoParams) -> MacrosListResult;
    "macros.save" => MacrosSave(MacrosSaveParams) -> MacrosSaveResult;
    "macros.delete" => MacrosDelete(MacrosDeleteParams) -> MacrosDeleteResult;
    "macros.expand" => MacrosExpand(MacrosExpandParams) -> MacrosExpandResult;
    "extensions.approvalReview" => ExtensionsApprovalReview(ExtensionApprovalReviewParams) -> ExtensionApprovalReviewResult;
    "extensions.approveVersion" => ExtensionsApproveVersion(ExtensionApproveVersionParams) -> ExtensionApproveVersionResult;
    "extensions.getSettings" => ExtensionsGetSettings(ExtensionSettingsParams) -> ExtensionSettingsResult;
    "extensions.setSetting" => ExtensionsSetSetting(ExtensionSetSettingParams) -> ExtensionSettingsResult;
    "extensions.resetSettings" => ExtensionsResetSettings(ExtensionSettingsParams) -> ExtensionSettingsResult;
    "extensions.contributions" => ExtensionsContributions(ExtensionContributionsParams) -> ExtensionContributionsResult;
    "extensions.activateContribution" => ExtensionsActivateContribution(ExtensionActivateContributionParams) -> ExtensionActivateContributionResult;
    "extensions.answerQuestion" => ExtensionsAnswerQuestion(ExtensionAnswerQuestionParams) -> ExtensionAnswerQuestionResult;
    "extensions.sandboxRenderView" => ExtensionsSandboxRenderView(ExtensionSandboxRenderViewParams) -> ExtensionSandboxRenderViewResult;
    "extensions.sandboxEvalConsole" => ExtensionsSandboxEvalConsole(ExtensionSandboxEvalConsoleParams) -> ExtensionSandboxEvalConsoleResult;
    "backups.list" => BackupsList(NoParams) -> BackupsListResult;
    "backups.create" => BackupsCreate(NoParams) -> BackupsCreateResult;
    "io.formats" => IoFormats(NoParams) -> IoFormatsResult;
    "io.exportPlan" => IoExportPlan(IoExportPlanParams) -> IoExportPlanResult;
    "projects.list" => ProjectsList(NoParams) -> ProjectsListResult;
    "flashcards.due" => FlashcardsDue(NoParams) -> FlashcardsDueResult;
    "flashcards.review" => FlashcardsReview(FlashcardReviewParams) -> FlashcardReviewResult;
    "flashcards.undo" => FlashcardsUndo(FlashcardsUndoParams) -> FlashcardsUndoResult;
    "flashcards.stats" => FlashcardsStats(NoParams) -> FlashcardsStatsResult;
    "flashcards.getSettings" => FlashcardsGetSettings(NoParams) -> FlashcardsSettingsDto;
    "flashcards.saveSettings" => FlashcardsSaveSettings(FlashcardsSaveSettingsParams) -> FlashcardsSettingsDto;
    "flashcards.fitFsrs" => FlashcardsFitFsrs(FlashcardsFitParams) -> FlashcardsFitResult;
    "flashcards.saveOcclusion" => FlashcardsSaveOcclusion(FlashcardsSaveOcclusionParams) -> FlashcardsSaveOcclusionResult;
    "habits.summary" => HabitsSummary(NoParams) -> HabitsSummaryResult;
    "habits.toggle" => HabitsToggle(HabitsToggleParams) -> HabitsToggleResult;
    "habits.create" => HabitsCreate(HabitsCreateParams) -> HabitsToggleResult;
    "habits.update" => HabitsUpdate(HabitsUpdateParams) -> HabitsToggleResult;
    "habits.delete" => HabitsDelete(HabitsDeleteParams) -> HabitsDeleteResult;
    "habits.log" => HabitsLog(HabitsLogParams) -> HabitsToggleResult;
    "gym.summary" => GymSummary(GymSummaryParams) -> GymSummaryResult;
    "gym.logSet" => GymLogSet(GymLogSetParams) -> GymMutationResult;
    "gym.startPlan" => GymStartPlan(GymStartPlanParams) -> GymMutationResult;
    "gym.toggleExercise" => GymToggleExercise(GymToggleExerciseParams) -> GymMutationResult;
    "gym.logWeight" => GymLogWeight(GymLogWeightParams) -> GymMutationResult;
    "gym.exercises" => GymExercises(GymExercisesParams) -> GymExercisesResult;
    "canvas.read" => CanvasRead(CanvasReadParams) -> CanvasDocument;
    "canvas.save" => CanvasSave(CanvasSaveParams) -> CanvasSaveResult;
    "conflicts.list" => ConflictsList(NoParams) -> ConflictsListResult;
    "conflicts.resolve" => ConflictsResolve(ConflictsResolveParams) -> ConflictsResolveResult;
    "replace.preview" => ReplacePreview(ReplacePreviewParams) -> ReplacePreviewResult;
    "replace.apply" => ReplaceApply(ReplaceApplyParams) -> ReplaceApplyResult;
    "replace.undo" => ReplaceUndo(ReplaceUndoParams) -> ReplaceUndoResult;
    "attachments.list" => AttachmentsList(AttachmentsListParams) -> AttachmentsListResult;
    "lock.status" => LockStatus(NoParams) -> LockStatus;
    "lock.unlock" => LockUnlock(LockUnlockParams) -> LockUnlockResult;
    "lock.lock" => LockLock(NoParams) -> LockLockResult;
    "lock.configure" => LockConfigure(LockConfigureParams) -> LockStatus;
    "lock.activity" => LockActivity(LockActivityParams) -> LockStatus;
    "encryption.status" => EncryptionStatus(PageIdParams) -> EncryptionStatusResult;
    "encryption.unlockNote" => EncryptionUnlockNote(EncryptionUnlockNoteParams) -> EncryptionUnlockNoteResult;
    "encryption.lockNote" => EncryptionLockNote(EncryptionLockNoteParams) -> EncryptionLockNoteResult;
    "encryption.encryptNote" => EncryptionEncryptNote(EncryptionEncryptNoteParams) -> EncryptionNoteTransformResult;
    "encryption.decryptNotePermanently" => EncryptionDecryptNotePermanently(EncryptionDecryptNoteParams) -> EncryptionNoteTransformResult;
    "encryption.encryptInline" => EncryptionEncryptInline(EncryptionEncryptInlineParams) -> EncryptionEncryptInlineResult;
    "encryption.decryptInline" => EncryptionDecryptInline(EncryptionDecryptInlineParams) -> EncryptionDecryptInlineResult;
    "notifications.list" => NotificationsList(NoParams) -> NotificationsListResult;
    "notifications.markAllRead" => NotificationsMarkAllRead(NoParams) -> NotificationsMarkAllReadResult;
    "trash.list" => TrashList(NoParams) -> TrashListResult;
    "trash.restore" => TrashRestore(TrashPathParams) -> TrashRestoreResult;
    "trash.deletePermanent" => TrashDeletePermanent(TrashPathParams) -> TrashDeleteResult;
    "trash.empty" => TrashEmpty(NoParams) -> TrashEmptyResult;
    "history.list" => HistoryList(PageIdParams) -> HistoryListResult;
    "history.read" => HistoryRead(HistorySnapshotParams) -> HistoryReadResult;
    "history.restore" => HistoryRestore(HistorySnapshotParams) -> PageDetail;
    "cleanup.scan" => CleanupScan(NoParams) -> CleanupScanResult;
    "cleanup.trash" => CleanupTrash(CleanupTrashParams) -> CleanupTrashResult;
    "periodic.list" => PeriodicList(PeriodicListParams) -> PeriodicListResult;
    "periodic.open" => PeriodicOpen(PeriodicOpenParams) -> PeriodicOpenResult;
    "templates.list" => TemplatesList(NoParams) -> TemplatesListResult;
    "templates.createPage" => TemplatesCreatePage(TemplateCreatePageParams) -> TemplateCreatePageResult;
    "templates.saveFromPage" => TemplatesSaveFromPage(TemplateSaveFromPageParams) -> TemplateSaveFromPageResult;
    "stats.summary" => StatsSummary(StatsSummaryParams) -> StatsSummaryResult;
    "page.qr" => PageQr(PageQrParams) -> PageQrResult;
    "dates.parse" => DatesParse(DatesParseParams) -> DatesParseResult;
    "vim.feed" => VimFeed(VimFeedParams) -> VimFeedResult;
    "vim.reset" => VimReset(VimResetParams) -> VimResetResult;
    "comments.list" => CommentsList(PageIdParams) -> CommentListResult;
    "comments.add" => CommentsAdd(CommentsAddParams) -> CommentListResult;
    "comments.resolve" => CommentsResolve(CommentsResolveParams) -> CommentListResult;
    "comments.delete" => CommentsDelete(CommentsDeleteParams) -> CommentListResult;
    "themes.list" => ThemesList(NoParams) -> ThemesListResult;
    "themes.apply" => ThemesApply(ThemesApplyParams) -> ThemesApplyResult;
    "drawing.list" => DrawingList(NoParams) -> DrawingListResult;
    "drawing.read" => DrawingRead(DrawingReadParams) -> DrawingSceneDto;
    "drawing.save" => DrawingSave(DrawingSaveParams) -> DrawingSaveResult;
    "drawing.importExcalidraw" => DrawingImportExcalidraw(DrawingImportExcalidrawParams) -> DrawingImportExcalidrawResult;
    "canvas.list" => CanvasList(NoParams) -> CanvasListResult;
    "bases.list" => BasesList(NoParams) -> BasesListResult;
    "bases.evaluate" => BasesEvaluate(BasesEvaluateParams) -> BasesEvaluateResult;
    "bases.save" => BasesSave(BasesSaveParams) -> BasesSaveResult;
    "bases.saveCells" => BasesSaveCells(BasesSaveCellsParams) -> BasesSaveCellsResult;
    "properties.list" => PropertiesList(NoParams) -> PropertiesListResult;
    "properties.manage" => PropertiesManage(PropertiesManageParams) -> PropertiesManageResult;
    "bookmarks.list" => BookmarksList(NoParams) -> BookmarksListResult;
    "bookmarks.save" => BookmarksSave(BookmarksSaveParams) -> BookmarksListResult;
    "page.merge" => PageMerge(PageMergeParams) -> PageMergeResult;
    "page.extract" => PageExtract(PageExtractParams) -> PageExtractResult;
    "page.createUnique" => PageCreateUnique(PageCreateUniqueParams) -> PageDetail;
    "page.random" => PageRandom(PageRandomParams) -> PageRandomResult;
    "page.linkMention" => PageLinkMention(PageLinkMentionParams) -> PageLinkMentionResult;
    "page.saveAttachment" => PageSaveAttachment(PageSaveAttachmentParams) -> PageSaveAttachmentResult;
    "templates.insert" => TemplatesInsert(TemplatesInsertParams) -> TemplatesInsertResult;
    "snippets.list" => SnippetsList(NoParams) -> SnippetsListResult;
    "snippets.save" => SnippetsSave(SnippetsSaveParams) -> SnippetsListResult;
    "snippets.toggle" => SnippetsToggle(SnippetsToggleParams) -> SnippetsListResult;
    "snippets.delete" => SnippetsDelete(SnippetsDeleteParams) -> SnippetsListResult;
    "hotkeys.list" => HotkeysList(NoParams) -> HotkeysListResult;
    "hotkeys.set" => HotkeysSet(HotkeysSetParams) -> HotkeysListResult;
    "hotkeys.resetAll" => HotkeysResetAll(NoParams) -> HotkeysListResult;
    "workspaces.list" => WorkspacesList(NoParams) -> WorkspacesListResult;
    "workspaces.save" => WorkspacesSave(WorkspacesSaveParams) -> WorkspacesListResult;
    "graph.saveConfig" => GraphSaveConfig(GraphSaveConfigParams) -> GraphConfigDto;
    "format.convert" => FormatConvert(FormatConvertParams) -> FormatConvertResult;
    "tabs.pin" => TabsPin(TabsPinParams) -> TabsState;
    "backups.restore" => BackupsRestore(BackupsRestoreParams) -> BackupsRestoreResult;
    "backups.saveConfig" => BackupsSaveConfig(BackupsSaveConfigParams) -> BackupsListResult;
    "backups.delete" => BackupsDelete(BackupsDeleteParams) -> BackupsDeleteResult;
    "backups.runScheduled" => BackupsRunScheduled(NoParams) -> BackupsRunScheduledResult;
    "backups.restoreFromFile" => BackupsRestoreFromFile(BackupsRestoreFromFileParams) -> BackupsRestoreResult;
    "qr.encode" => QrEncode(QrEncodeParams) -> PageQrResult;
    "qr.receive" => QrReceive(QrReceiveParams) -> QrReceiveResult;
    "io.analyzeCsv" => IoAnalyzeCsv(IoAnalyzeCsvParams) -> IoCsvAnalysisResult;
    "io.importFiles" => IoImportFiles(IoImportFilesParams) -> IoImportFilesResult;
    "io.exportPage" => IoExportPage(IoExportPageParams) -> IoExportPageResult;
    "spell.check" => SpellCheck(SpellCheckParams) -> SpellCheckResult;
    "spell.checkBatch" => SpellCheckBatch(SpellCheckBatchParams) -> SpellCheckBatchResult;
    "spell.suggest" => SpellSuggest(SpellSuggestParams) -> SpellSuggestResult;
    "spell.addWord" => SpellAddWord(SpellWordParams) -> SpellConfigResult;
    "spell.ignoreWord" => SpellIgnoreWord(SpellWordParams) -> SpellConfigResult;
    "spell.getConfig" => SpellGetConfig(NoParams) -> SpellConfigResult;
    "spell.setConfig" => SpellSetConfig(SpellSetConfigParams) -> SpellConfigResult;
    "writing.presets" => WritingPresets(NoParams) -> WritingPresetsResult;
    "writing.diff" => WritingDiff(WritingDiffParams) -> WritingDiffResult;
    "writing.request" => WritingRequest(WritingRunParams) -> WritingRequestResult;
    "writing.finish" => WritingFinish(WritingRunParams) -> WritingFinishResult;
    "editor.blockRefs" => EditorBlockRefs(EditorBlocksParams) -> EditorBlocksResult;
    "editor.headings" => EditorHeadings(EditorHeadingsParams) -> EditorHeadingsResult;
    "editor.inputRule" => EditorInputRule(EditorInputRuleParams) -> EditorInputRuleResult;
    "editor.pasteHtml" => EditorPasteHtml(EditorPasteHtmlParams) -> EditorPasteHtmlResult;
    "table.mutate" => TableMutate(TableMutateParams) -> TableMutateResult;
    "table.exportCsv" => TableExportCsv(TableExportCsvParams) -> TableExportCsvResult;
    "journal.dayContext" => JournalDayContext(JournalDayContextParams) -> JournalDayContextResult;
    "journal.capture" => JournalCapture(JournalCaptureParams) -> QuickCaptureResult;
    "pages.listMeta" => PagesListMeta(PagesListMetaParams) -> PagesListMetaResult;
    "pages.bulkAction" => PagesBulkAction(PagesBulkActionParams) -> PagesBulkActionResult;
    "tags.rename" => TagsRename(TagsRenameParams) -> TagsRenameResult;
    "tags.blocks" => TagsBlocks(TagsBlocksParams) -> TagsBlocksResult;
    "search.savedList" => SearchSavedList(NoParams) -> SearchSavedListResult;
    "search.save" => SearchSave(SearchSaveParams) -> SearchSavedListResult;
    "search.delete" => SearchDelete(SearchDeleteParams) -> SearchSavedListResult;
    "vault.getConfig" => VaultGetConfig(NoParams) -> VaultConfigDto;
    "vault.setConfig" => VaultSetConfig(VaultConfigPatch) -> VaultConfigDto;
    "layout.get" => LayoutGet(NoParams) -> UiLayoutSnapshot;
    "layout.set" => LayoutSet(UiLayoutPatch) -> UiLayoutSnapshot;
    "layout.reset" => LayoutReset(NoParams) -> UiLayoutSnapshot;
    "media.modelsStatus" => MediaModelsStatus(NoParams) -> MediaModelsStatusResult;
    "media.modelAction" => MediaModelAction(MediaModelActionParams) -> MediaModelsStatusResult;
    "widgets.snapshot" => WidgetsSnapshot(WidgetsSnapshotParams) -> WidgetsSnapshotResult;
    "widgets.applyInbox" => WidgetsApplyInbox(WidgetsApplyInboxParams) -> WidgetsApplyInboxResult;
    "reminders.snooze" => RemindersSnooze(RemindersSnoozeParams) -> RemindersSnoozeResult;
    "reminders.dismissMissed" => RemindersDismissMissed(RemindersDismissMissedParams) -> RemindersDismissMissedResult;
    "runtime.inspect" => RuntimeInspect(NoParams) -> RuntimeInspectResult;
    "plugin.docs.list" => PluginDocsList(NoParams) -> PluginDocsListResult;
    "plugin.docs.read" => PluginDocsRead(PluginDocsReadParams) -> PluginDocsReadResult;
    "plugins.profile.get" => PluginsProfileGet(PluginsProfileScopeParams) -> ResolvedPluginProfileDto;
    "plugins.profile.setDeviceOverride" => PluginsProfileSetDeviceOverride(PluginsProfileDevicePatchParams) -> ResolvedPluginProfileDto;
    "plugins.toolsets.set" => PluginsToolsetsSet(PluginsToolsetsSetParams) -> PluginsToolsetsSetResult;
    "agents.presets.list" => AgentsPresetsList(NoParams) -> AgentsPresetsListResult;
    "agents.presets.save" => AgentsPresetsSave(AgentsPresetSaveParams) -> AgentsPresetsListResult;
    "agents.presets.delete" => AgentsPresetsDelete(AgentsPresetDeleteParams) -> AgentsPresetsListResult;
}
