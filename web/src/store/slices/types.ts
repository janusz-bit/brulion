import type { ToastItem } from '@/components';
import type {
  AccentName,
  AcpDeliveryDto,
  AcpEventDto,
  AcpThreadDelegateArgs,
  AcpThreadNotesAccessDto,
  AcpThreadSendResultDto,
  AgentDrawingPreview,
  AgentMode,
  AgentProposedChange,
  AgentQuestionCard,
  AgentsRecordTurnParams,
  AgentThread,
  AiConfigDto,
  AiWritingArgs,
  AiWritingResultDto,
  AppearanceParams,
  AppSettingsSnapshot,
  AppUpdateStatusDto,
  AttachmentFilterKind,
  AttachmentItem,
  BackupsDeleteResult,
  BackupsListResult,
  BackupsRestoreFromFileParams,
  BackupsRestoreResult,
  BackupsRunScheduledResult,
  BackupsSaveConfigParams,
  BrulionClient,
  CalDavCalendarSummaryDto,
  CalDavConfigDto,
  CalDavCreateEventPayload,
  CalDavDeleteEventPayload,
  CalDavEventMutationResult,
  CalDavRsvpEventPayload,
  CalDavSyncResult,
  CalDavUpdateEventPayload,
  CalendarItem,
  CalendarViewMode,
  CanvasDocument,
  CleanupScanResult,
  CodeProjectSummary,
  CommandEntry,
  CommentListResult,
  CommentsAddParams,
  ConflictEntry,
  ConflictResolutionChoice,
  DatesParseResult,
  DesktopSettingsDto,
  DesktopSettingsPatch,
  DestinationKind,
  DrawingImportExcalidrawResult,
  DrawingSaveParams,
  DrawingSaveResult,
  DrawingSceneDto,
  DrawingSummaryDto,
  EditorBlockRefDto,
  EditorCommand,
  EditorHeadingRefDto,
  EditorInputRuleResult,
  EditorPasteHtmlResult,
  EditorStateResult,
  EncryptionDecryptInlineResult,
  EncryptionEncryptInlineResult,
  EncryptionNoteTransformResult,
  EncryptionStatusResult,
  EncryptionUnlockNoteResult,
  ExtCommandResultDto,
  ExtensionAppOverlayDto,
  ExtensionContributionDto,
  ExtensionQuestionDto,
  ExtensionSharedDto,
  ExtensionSummary,
  ExternalCalendarEventDto,
  FlashcardDeckSummary,
  FlashcardItem,
  FlashcardRating,
  FlashcardsFitParams,
  FlashcardsFitResult,
  FlashcardsSaveSettingsParams,
  FlashcardsSettingsDto,
  FlashcardsStatsResult,
  FolderCreateResult,
  FolderDeleteResult,
  FolderRelocateResult,
  GraphDataResult,
  GymLogSetParams,
  GymLogWeightParams,
  GymMutationResult,
  GymStartPlanParams,
  GymSummaryResult,
  GymToggleExerciseParams,
  GymUnit,
  HabitEntry,
  HabitsCreateParams,
  HabitsLogParams,
  HabitsUpdateParams,
  HistoryEntryDto,
  HistoryReadResult,
  HotkeyBindingDto,
  IoCapabilitiesDto,
  IoExportPlanResult,
  IoFormatsResult,
  IpcStatusDto,
  JournalDay,
  JournalDayContextResult,
  KeychainStatusDto,
  LinkedDevice,
  LockActivityEvent,
  LockConfigureParams,
  LockStatus,
  LockUnlockResult,
  MacrosExpandResult,
  MacrosSaveParams,
  NavigateTarget,
  NotificationItem,
  OutlineHeading,
  OutlineStyle,
  PageBacklinksResult,
  PageDetail,
  PageMetaEntry,
  PageQrResult,
  PageRichBlocksResult,
  PagesBulkActionParams,
  PagesBulkActionResult,
  PageStatsDto,
  PeriodicKind,
  PeriodicListResult,
  PlatformKind,
  QuickCaptureResult,
  RecentVault,
  ReplaceApplyResult,
  ReplacePreviewResult,
  ReplaceUndoResult,
  RpcParams,
  SavedSearchDto,
  SavedTaskQuery,
  ScheduleListDto,
  ScheduleRuleDto,
  SearchResult,
  SearchSaveParams,
  SpeechSegmentDto,
  SpellCheckBatchResult,
  SpellCheckResult,
  SpellConfigResult,
  SpellDictionaryStatusDto,
  SpellSetConfigParams,
  SyncDeletionItemDto,
  SyncHistoryRunDto,
  SyncProgressDto,
  SyncStatus,
  TabItem,
  TableExportCsvResult,
  TableMutateResult,
  TableOp,
  TagEntry,
  TagsBlocksResult,
  TagsRenameResult,
  TaskCounts,
  TaskFilter,
  TaskItem,
  TaskPageOption,
  TaskSection,
  TasksListParams,
  TasksSaveQueryParams,
  TasksTimeSummaryParams,
  TasksTimeSummaryResult,
  TasksUpdateParams,
  TemplateEntryDto,
  ThemeMode,
  ThemePageDto,
  TodaySummary,
  TrashItemDto,
  TreeListResult,
  UiDensity,
  UiLanguage,
  UiLayoutPatch,
  UiLayoutSnapshot,
  UpcomingReminder,
  UserMacroEntry,
  VaultDeleteResult,
  VaultStatsDto,
  VimFeedParams,
  VimFeedResult,
  WebhookListDto,
  WritingPresetDto,
} from '@/rpc';
import type {
  ExtNotificationEventDto,
  ExtTimersEventDto,
  PendingEphemeralApprovalDto,
} from '@/rpc/nativeBridge';
import type { FlowResetOptions, FlowResetResult } from '@/shell/flowHarness';
import type { SettingsSectionId } from '../appStore';

export type StoreGetter = () => AppState;

export type SliceCreator<T extends Partial<AppState>> = (
  set: StoreSetter,
  get: StoreGetter,
) => T;

export type InspectorTab = 'outline' | 'links' | 'comments' | 'day' | 'graph' | 'stack';

/**
 * The block a comment being written is about. A block is named in a comment's file by its
 * `^id` (docs/SYNTAX.md "Comments"); one that has none yet gets it when the comment is sent,
 * so a comment given up leaves the note as it was.
 */
export interface PendingCommentBlock {
  pageId: string;
  /** The editor's id of the block (`blk-…`); `null` when only its `^id` is known. */
  editorBlockId: string | null;
  /** The block's `^id` (no `^`), when it has one. */
  blockId: string | null;
}

/** The one block whose threads the Comments panel lists, by its `^id`. */
export interface CommentsBlockFilter {
  pageId: string;
  blockId: string;
}

export interface StackedSidebarPage {
  id: string;
  title: string;
  content: string;
  tags: string[];
  collapsed: boolean;
  loading?: boolean;
  /** An encrypted note: its `content` is decrypted text, taken out when the note locks. */
  encrypted?: boolean;
}

export type MaintenanceTab = 'backups' | 'trash' | 'cleanup' | 'stats';

export type FolderModalState =
  | { mode: 'create-folder'; parentFolderId?: string }
  | { mode: 'rename-folder'; folderId: string; folderName: string }
  | { mode: 'move-folder'; folderId: string; folderName: string }
  | { mode: 'move-page'; pageId: string }
  | null;

export type StartScreenReason = 'first-run' | 'after-intro' | 'switch' | 'sync-focus';

export interface GlobalTimerItem {
  id: string;
  kind: 'rest' | 'quick';
  source?: 'builtin' | 'extension';
  extensionId?: string;
  extensionTitle?: string;
  timerId?: string;
  message?: string;
  subject: string;
  durationSeconds: number;
  remainingSeconds: number;
  endAtMs: number | null;
  state: 'running' | 'paused' | 'done';
  originDestination?: DestinationKind;
}

export interface ActiveAiToolStep {
  id: string;
  toolName: string;
  summary: string;
  status: 'running' | 'done' | 'failed';
  startedAtMs: number;
  finishedAtMs?: number;
}

export interface ActiveAiStreamState {
  streamId: string;
  /** Set when this live stream belongs to a linked desktop ACP coding session. */
  acpSessionId?: string;
  threadId: string;
  messageId: string;
  status: 'connecting' | 'streaming' | 'tool' | 'stopped' | 'error';
  text: string;
  thinking: string;
  toolSteps: ActiveAiToolStep[];
  proposedChanges: AgentProposedChange[];
  question?: AgentQuestionCard;
  drawings: AgentDrawingPreview[];
  startedAtMs: number;
  error?: string;
}

/**
 * Where an item of the UI was used (docs/EXTENSIONS.md "Items of the UI"): the page and block
 * line in the editor's places, the selection, the folder tree's row, the share.
 */
export interface ContributionContext {
  pagePath?: string;
  line?: number;
  selection?: string;
  /** `folderMenu`: the row's path from the notebook's root. */
  path?: string;
  /** `folderMenu`: the row is a folder. */
  folder?: boolean;
  shared?: ExtensionSharedDto;
}

export interface StartAcpTurnStreamParams {
  get: () => AppState;
  set: (
    partial:
      | AppState
      | Partial<AppState>
      | ((state: AppState) => AppState | Partial<AppState>),
  ) => void;
  acpRouted: AcpThreadSendResultDto & { sessionId: string };
  trimmedMessage: string;
  /** The messages of the thread before the send. */
  knownMessageIds: ReadonlySet<string>;
  /** The notebook the thread is in: the one open at the send. */
  notebook: string;
  /** What was open when the message was written (`openedThread`). */
  openedAtSend: OpenConversation | null;
  onThread?: (threadId: string, isTaken: boolean) => void;
  fallbackThreadId?: string;
  effectiveProject?: string;
  effectiveMode?: AgentMode;
  effectiveModel?: string;
  explicitAgentId?: string;
  explicitNotesAccess?: boolean;
  explicitEnvMode?: string;
  explicitTargetDeviceId?: string;
  /** What becomes of the message on its way to a paired computer; `null`: the agent has it. */
  delivery: Promise<AcpDeliveryDto> | null;
  unsubAcp: () => void;
  earlyEvents: AcpEventDto[];
  bindSubscription: (targetSessionId: string, onEvent: (ev: AcpEventDto) => void) => void;
}

/** What of the agents was open: the thread, or the start field of a project, of a notebook. */
export type OpenConversation = Pick<
  AppState,
  'vaultPath' | 'activeThreadId' | 'activeProjectFilter'
> & {
  /** What stands in the field of the open thread. */
  typed: string;
};

export interface AiReportTarget {
  responseText: string;
  promptText?: string;
  modelName?: string;
  placeCode?: string;
}

export interface GlobalMediaTrack {
  id: string;
  path: string;
  title: string;
  src: string;
  kind: 'audio' | 'video';
  sourcePageId?: string;
  sourcePageTitle?: string;
  startSeconds?: number;
  transcript?: SpeechSegmentDto[];
  fullscreenOpen?: boolean;
}

export interface ExtensionQuestionNativeContext {
  nativeVm: true;
  isWasm: boolean;
  onResolved?: (res: ExtCommandResultDto) => void;
}

export type ExtensionApprovalTarget =
  | { kind: 'vault'; extensionId: string; path?: string }
  | { kind: 'ephemeral'; extensionId: string; pending: PendingEphemeralApprovalDto };

/**
 * What a window does when another notebook is opened (docs/TAURI.md "Each window has its notebook"):
 * the main one opens it, the quick capture and the tray's calendar start again with it, and a note's
 * window is of its own notebook only.
 */
export type WindowTie = 'leads' | 'follows' | 'stays';

export interface AppState {
  windowTie: WindowTie;
  /** A note's window whose notebook is not the open one: the shell answers nothing about it. */
  notebookIsAway: boolean;
  /**
   * Such a window was told to go without the text only it holds, by the quit that still waits for
   * another window (`mayQuit`). The text is there until the app ends.
   */
  keptTextIsLetGo: boolean;
  ready: boolean;
  loading: boolean;
  error: string | null;
  client: BrulionClient | null;
  unsubscribe: (() => void) | null;
  nativeCleanup: (() => void) | null;

  // Appearance & localization
  platform: PlatformKind;
  language: UiLanguage;
  dark: boolean;
  themeMode: ThemeMode;
  newLook: boolean;
  borderlessSheet: boolean;
  /** The user's "UI & editor zoom", 1 = 100% (this device's, as `borderlessSheet`). */
  uiZoom: number;
  accent: AccentName;
  customAccent: string;
  lightSurface: string;
  darkSurface: string;
  interfaceScale: number;
  density: UiDensity;
  uiFont: string;
  readingFont: string;
  monoFont: string;
  outlineStyle: OutlineStyle;
  reduceMotion: boolean;
  themeCssVars: Record<string, string>;
  uiLayout: UiLayoutSnapshot | null;
  hotkeys: HotkeyBindingDto[];

  // Vault
  vaultPath: string;
  vaultName: string;
  recentVaults: RecentVault[];
  isDocsVault: boolean;
  previousVaultPath: string | null;
  widgetRevision: number;
  /**
   * How many notebooks were opened locked and then unlocked. The side panel and the view on the
   * screen ask for lists of their own when the notebook changes. Those were refused, and some still
   * show the notebook before it: `AppShell` makes both anew.
   */
  openedBehindLock: number;
  /**
   * Monotonic counter incremented exclusively by opt-in harness `resetForFlow()` so `App`
   * cleanly remounts `AppShell` between flows without reloading the browser page. Always `0` in
   * normal production sessions.
   */
  flowResetEpoch: number;

  // Navigation & tabs
  activeDestination: DestinationKind;
  activePageId: string | null;
  activeExtensionId: string | null;
  activeExtensionViewId: string | null;
  /** The PDF viewer's file as its target names it, `#page=N` included. */
  activeFilePath: string | null;
  attachmentOpenRequest: { path: string; seq: number } | null;
  /** The web viewer's address as its target names it. */
  activeUrl: string | null;
  splitPageId: string | null;
  splitPage: PageDetail | null;
  activeThreadId: string | null;
  activeProjectFilter: string | null;
  activeTag: string | null;
  pendingPairOffer: { host?: string; code?: string; raw?: string } | null;
  selectedCalendarDate: string;
  navigationOrigin: { title: string; target: NavigateTarget } | null;
  arrivedFromPage: { id: string; title: string } | null;
  historyBack: NavigateTarget[];
  historyForward: NavigateTarget[];
  tabs: TabItem[];
  activeTabId: string;

  // Shell chrome
  sidebarOpen: boolean;
  inspectorOpen: boolean;
  inspectorTab: InspectorTab;
  stackedPages: StackedSidebarPage[];
  focusMode: boolean;
  stackedTabs: boolean;
  splitDirection: 'vertical' | 'horizontal';
  restrictedMode: boolean;
  mobileDrawerOpen: boolean;
  mobileInspectorOpen: boolean;
  paletteOpen: boolean;
  switcherOpen: boolean;
  shortcutsOpen: boolean;
  conflictModalOpen: boolean;
  vaultSwitcherOpen: boolean;
  folderModal: FolderModalState;
  globalReplaceOpen: boolean;
  notificationsOpen: boolean;
  maintenanceModalOpen: boolean;
  maintenanceModalTab: MaintenanceTab;
  templatePickerOpen: boolean;
  appLockModalOpen: boolean;
  themePagesModalOpen: boolean;
  drawingBoardOpen: boolean;
  drawingDraftId: string | null;
  activeDrawingPath: string | null;
  drawingInsertTargetPageId: string | null;
  scanViewOpen: boolean;
  scanInsertTargetPageId: string | null;
  introOpen: boolean;
  /** The component gallery (palette → Component gallery; `app command component-gallery-open`). */
  componentGalleryOpen: boolean;
  introRerun: boolean;
  startScreenOpen: boolean;
  startScreenReason: StartScreenReason;
  pendingNotebookStyle: 'outline' | 'document';
  defaultVaultPath: string;
  logsOpen: boolean;
  quickCaptureOpen: boolean;
  quickCaptureInitialText: string;
  trayPreviewOpen: boolean;
  desktopSettings: DesktopSettingsDto | null;
  ipcStatus: IpcStatusDto | null;
  updateStatus: AppUpdateStatusDto | null;
  updateDismissedSession: boolean;
  checkingUpdate: boolean;
  activeTimers: GlobalTimerItem[];
  primaryTimerId: string | null;
  spellEnabled: boolean;
  spellAvailable: boolean;
  spellDictionaries: SpellDictionaryStatusDto[];
  spellLanguages: string[];
  spellDictionary: string[];
  spellRevision: number;
  writingPresets: WritingPresetDto[];
  writingDialog: {
    open: boolean;
    /** The note `sourceText` is from: the dialog goes with a lock of it. */
    pageId?: string;
    blockId?: string;
    sourceText: string;
    scope: 'block' | 'selection';
    pageContext?: string;
    onApplyReplace?: (text: string) => void;
    onApplyInsertBelow?: (text: string) => void;
  } | null;
  toasts: ToastItem[];

  // Backend snapshots (zero business logic in TS)
  tree: TreeListResult | null;
  journalDays: JournalDay[];
  /** The local day `journalDays` was read on (its `isToday` is of that one); '' before that. */
  journalReadOn: string;
  journalDayContext: JournalDayContextResult | null;
  pagesMeta: PageMetaEntry[];
  savedSearches: SavedSearchDto[];
  totalDaysWithNotes: number;
  todaySummary: TodaySummary | null;
  activePage: PageDetail | null;
  activePageBacklinks: PageBacklinksResult;
  activePageOutline: OutlineHeading[];
  activePageRichBlocks: PageRichBlocksResult | null;
  activePageEncryption: EncryptionStatusResult | null;
  taskFilter: TaskFilter;
  taskListParams: TasksListParams;
  taskSections: TaskSection[];
  taskCounts: TaskCounts;
  taskAvailableTags: string[];
  taskAvailablePages: TaskPageOption[];
  taskQueryText: string;
  savedTaskQueries: SavedTaskQuery[];
  calendarItems: CalendarItem[];
  calendarRange: { start: string; end: string; view: CalendarViewMode } | null;
  externalCalendarEvents: ExternalCalendarEventDto[];
  externalCalendarSummaries: CalDavCalendarSummaryDto[];
  calendarToday: string;
  caldavConfig: CalDavConfigDto;
  caldavSyncing: boolean;
  caldavLastSyncError: string;
  searchQuery: string;
  searchSemantic: boolean;
  searchResults: SearchResult[];
  /** Attachments the last `search.query` had not read yet (0: its results are complete). */
  searchAttachmentsPending: number;
  tags: TagEntry[];
  graph: GraphDataResult;
  commands: CommandEntry[];
  recentCommandIds: string[];
  syncStatus: SyncStatus;
  syncRecoveryKey: string | null;
  syncProgress: SyncProgressDto | null;
  syncPendingDeletions: SyncDeletionItemDto[];
  syncDeletionGuardOpen: boolean;
  syncHistory: SyncHistoryRunDto[];
  syncKeychain: KeychainStatusDto;
  agentThreads: AgentThread[];
  agentDevices: LinkedDevice[];
  aiConfig: AiConfigDto;
  aiConfigLoading: boolean;
  aiConfigHydrated: boolean;
  scheduledRules: ScheduleRuleDto[];
  scheduledDueCount: number;
  webhookState: WebhookListDto;
  preferredSettingsSection: SettingsSectionId | null;
  settingsMobileSection: SettingsSectionId | null;
  settingsSearchOpen: boolean;
  /** Extension panel the Extensions view should focus on next mount (e.g. `'gym'`). */
  preferredExtensionId: string | null;
  waitingAgentsCount: number;
  runningAgentsCount: number;
  upcomingReminder: UpcomingReminder | null;
  settings: AppSettingsSnapshot | null;
  extensions: ExtensionSummary[];
  extensionOverlay: ExtensionAppOverlayDto | null;
  /** Goes up with every `extensions.changed`: what is known of the VM is asked for again. */
  extensionsRevision: number;
  /** Goes up with every `vault.changed` (except `closed`): cached extension macros/views refresh. */
  vaultRevision: number;
  bypassedViewReplacements: Record<string, boolean>;
  projects: CodeProjectSummary[];
  backupsInfo: BackupsListResult | null;
  ioFormats: IoFormatsResult | null;
  ioCapabilities: IoCapabilitiesDto | null;
  ioExportPlan: IoExportPlanResult | null;
  flashcards: FlashcardItem[];
  flashcardsDecks: FlashcardDeckSummary[];
  flashcardsDueCount: number;
  flashcardsReviewedToday: number;
  flashcardsUndoSteps: unknown[][];
  flashcardsStats: FlashcardsStatsResult | null;
  flashcardsSettings: FlashcardsSettingsDto | null;
  habits: HabitEntry[];
  habitsToday: string;
  /** Why the file of the habits' ticks cannot be read: no habit is shown and none is changed. */
  habitsFileProblem: string | null;
  gymSummary: GymSummaryResult | null;
  gymUnit: GymUnit;
  activeCanvas: CanvasDocument | null;
  /**
   * The board (other than the synthetic `canvas-main`) whose explicit `canvas.read` is the newest
   * one still on its way, or null. While it is set, `CanvasView` must not open the first listed
   * board in its place.
   */
  canvasRequestedId: string | null;
  activeBasePath: string | null;
  conflicts: ConflictEntry[];
  attachments: AttachmentItem[];
  attachmentsTotalBytes: number;
  attachmentsKind: AttachmentFilterKind;
  attachmentsQuery: string;
  /**
   * Whether `attachments.list` has answered (or failed) since the notebook was opened: until it
   * has, embeds the index would have to place show a placeholder (`resolveNoteAssetUrl`).
   */
  attachmentsHydrated: boolean;
  lockStatus: LockStatus;
  notifications: NotificationItem[];
  notificationsUnreadCount: number;
  trashItems: TrashItemDto[];
  pageHistory: HistoryEntryDto[];
  activeHistoryRead: HistoryReadResult | null;
  /** What the clean-up found last; `null` before the first look at this notebook. */
  cleanupScan: CleanupScanResult | null;
  periodicNotes: PeriodicListResult | null;
  templates: TemplateEntryDto[];
  activePageStats: PageStatsDto | null;
  vaultStats: VaultStatsDto | null;
  pageQr: PageQrResult | null;

  // Wave 9: Editor Power Features & Drawing
  vimModeEnabled: boolean;
  vimMode: string;
  vimStatusText: string;
  vimCommandBuffer: string;
  vimMessage: string | null;
  activePageComments: CommentListResult | null;
  themePages: ThemePageDto[];
  activeThemePath: string | null;
  drawingsList: DrawingSummaryDto[];

  // Wave 13A: Selection toolbar cross-view handoffs
  pendingCommentQuote: string | null;
  /** Counts the locks of encrypted notes: a component drops its own copies of their text then. */
  encryptionLockRevision: number;
  /** The block the next comment is about ("Comment on selection" in a block); the panel takes it. */
  pendingCommentBlock: PendingCommentBlock | null;
  /** The Comments panel lists only this block's threads (a block's comment badge was opened). */
  commentsBlockFilter: CommentsBlockFilter | null;
  pendingAgentPrompt: string | null;
  pendingInlineEncrypt: { pageId: string; text: string } | null;
  pendingJumpLine: { pageId: string; line: number } | null;
  /**
   * The last rename or move of a page: its id before and after (a page's id is its path). A view
   * showing the page under its old id keeps what the user does in it — the caret, a block being
   * typed, a Source text not saved — when the id it is handed next is this one's `to`.
   */
  lastPageRename: { from: string; to: string } | null;

  // Actions
  bootstrap: (client?: BrulionClient) => Promise<void>;
  /**
   * Opt-in UI flow test harness reset (`docs/UI-FLOW-SPEC.md` §4.1): cancels pending WASM
   * persistence saves, clears all transient Zustand state/drafts/timers/guards/probes, imports
   * `snapshotJson` in place via `bridge.importSnapshot`, and cleanly re-hydrates the store while
   * keeping the mounted WASM client alive. Refuses with an explicit error outside harness mode.
   */
  resetForFlow: (snapshotJson: string, opts?: FlowResetOptions) => Promise<FlowResetResult>;
  dispose: () => void;
  navigate: (
    target: NavigateTarget,
    options?: {
      openTab?: boolean;
      /**
       * Open the target in a new tab. Without it navigation happens inside the active tab (as in
       * the pre-Rust app), so moving around does not leave a tab per visited view.
       */
      newTab?: boolean;
      recordHistory?: boolean;
      arrivedFromPage?: { id: string; title: string } | null;
    },
  ) => Promise<void>;
  goBack: () => Promise<void>;
  goForward: () => Promise<void>;
  selectTab: (tabId: string) => Promise<void>;
  closeTab: (tabId: string) => Promise<void>;
  refreshCoreData: () => Promise<void>;
  openPage: (
    pageId: string,
    options?: {
      title?: string;
      target?: NavigateTarget;
      fromLink?: boolean;
      line?: number;
      heading?: string;
      asNote?: boolean;
    },
  ) => Promise<void>;
  clearPendingJumpLine: () => void;
  /**
   * Opens a day of the journal (`YYYY-MM-DD`) as its page, whether the day has a note or not: a
   * day without one opens as what it starts with — the journal template, or nothing — and its
   * file is written by the first change there (`journal.dayPage`). Opening a day makes nothing.
   */
  openJournalDay: (
    date: string,
    origin?: { title: string; target: NavigateTarget; fromLink?: boolean },
  ) => Promise<void>;
  /**
   * Opens the note a clicked `[[target]]` names: the page it resolves to, otherwise a new empty
   * page made for it (`page.followLink`, docs/SYNTAX.md §2). `fromPageId` is the note the link is
   * written in (relative links, aliases). Same-page `[[#Heading]]` links and attachments do
   * nothing here.
   */
  followLink: (
    target: string,
    options?: {
      fromPageId?: string;
      origin?: { title: string; target: NavigateTarget; fromLink?: boolean };
    },
  ) => Promise<void>;
  setActiveTag: (tag: string | null) => void;
  setPendingPairOffer: (offer: { host?: string; code?: string; raw?: string } | null) => void;
  snoozeReminder: (pageId: string, line: number, minutes: number) => Promise<boolean>;
  dismissMissedReminders: (params?: { id?: string; ids?: string[] }) => Promise<number>;
  loadPageRichBlocks: (pageId: string) => Promise<void>;
  /** Rich blocks (calc results, tables, embeds…) of any page, without touching the active page. */
  fetchPageRichBlocks: (pageId: string) => Promise<PageRichBlocksResult | null>;
  createPage: (title?: string, folderId?: string) => Promise<PageDetail | null>;
  /**
   * Like `createPage`, but always makes a fresh note instead of reusing a case-twin (`existing`),
   * numbering `2..=100` when needed. Use whenever the caller is about to write content into it.
   */
  createNewPage: (title?: string, folderId?: string) => Promise<PageDetail | null>;
  createFolder: (name: string, parentFolderId?: string) => Promise<FolderCreateResult | null>;
  renameFolder: (folderId: string, name: string) => Promise<FolderRelocateResult | null>;
  moveFolder: (folderId: string, targetFolderId: string) => Promise<FolderRelocateResult | null>;
  deleteFolder: (folderId: string) => Promise<FolderDeleteResult | null>;
  /** Answers once the page has its new name, as `setPageProperty` once the note is written. */
  renamePage: (pageId: string, title: string) => Promise<void>;
  movePage: (pageId: string, folderId: string) => Promise<PageDetail | null>;
  togglePageFavorite: (pageId: string) => Promise<void>;
  /**
   * `baseValue`: the value the change was made from; another one in the note is a `conflict`.
   * `onlyNew`: adds the property and changes none; a name the note has already is `exists`.
   *
   * Answers once the note is written and shown. The lists beside it are read again after that: what
   * is typed on in the field waits for this answer (`useTypedField`), and Android may not leave the
   * app the time to read a whole notebook first.
   */
  setPageProperty: (
    pageId: string,
    key: string,
    value: string,
    valueType?: string,
    options?: { baseValue?: string; onlyNew?: boolean },
  ) => Promise<void>;
  deletePageProperty: (pageId: string, key: string, baseValue?: string) => Promise<void>;
  /**
   * Writes the page whole. With `options.baseContent` (the note's text `content` was made from)
   * the write is compare-and-swap: when the note no longer reads as that, nothing is written and
   * the call fails with an error `rpcConflictOf` reads the note's current text from. Without it
   * the write is unconditional. With `options.vaultPath` (the notebook the note was read from)
   * nothing is written while another one is open (code `other_vault`).
   */
  savePageContent: (
    pageId: string,
    content: string,
    title?: string,
    options?: { baseContent?: string; vaultPath?: string },
  ) => Promise<void>;
  deletePage: (pageId: string) => Promise<void>;
  /**
   * Runs `command` on the note. The answer waits for what is read again after it (the tree, the
   * tasks, the tags, on Android the alarms too); `onSaved` has it as soon as the note is written and
   * its blocks are shown.
   */
  runEditorCommand: (
    pageId: string,
    command: EditorCommand,
    onSaved?: (res: EditorStateResult) => void,
  ) => Promise<EditorStateResult | null>;
  captureToToday: (text: string) => Promise<void>;
  /**
   * Quick capture: `text` goes to today's journal as the shell reads it — a date phrase in it
   * ("jutro o 18", "w piątek") makes the line a task with a reminder or a due date. Answers with
   * what the line became, `null` without a notebook or a text.
   */
  quickCapture: (text: string) => Promise<QuickCaptureResult | null>;
  loadTasks: (filter?: TaskFilter, query?: string, extra?: Partial<TasksListParams>) => Promise<void>;
  toggleTask: (taskId: string, done?: boolean) => Promise<void>;
  updateTask: (params: TasksUpdateParams) => Promise<TaskItem | null>;
  getTasksTimeSummary: (params?: TasksTimeSummaryParams) => Promise<TasksTimeSummaryResult | null>;
  loadSavedTaskQueries: () => Promise<void>;
  saveTaskQuery: (params: TasksSaveQueryParams) => Promise<SavedTaskQuery[]>;
  deleteTaskQuery: (id: string) => Promise<void>;
  addTask: (
    text: string,
    due?: string,
    reminder?: string,
    opts?: { alarm?: boolean; journalDate?: string; pageId?: string },
  ) => Promise<void>;
  loadCalendar: (start: string, end: string, view?: CalendarViewMode) => Promise<void>;
  loadExternalCalendarEvents: (fromDate: string, toDate: string) => Promise<void>;
  loadCaldavConfig: () => Promise<void>;
  setCaldavConfig: (config: CalDavConfigDto) => void;
  syncCaldavNow: () => Promise<CalDavSyncResult>;
  createCaldavEvent: (payload: CalDavCreateEventPayload) => Promise<CalDavEventMutationResult>;
  updateCaldavEvent: (payload: CalDavUpdateEventPayload) => Promise<CalDavEventMutationResult>;
  deleteCaldavEvent: (payload: CalDavDeleteEventPayload) => Promise<CalDavEventMutationResult>;
  rsvpCaldavEvent: (payload: CalDavRsvpEventPayload) => Promise<CalDavEventMutationResult>;
  setSelectedCalendarDate: (date: string) => void;
  runSearch: (
    query: string,
    semantic?: boolean,
    opts?: { caseSensitive?: boolean; regex?: boolean; sort?: string },
  ) => Promise<void>;
  searchExplain: string | null;
  searchError: string | null;
  runCommand: (commandId: string, argument?: string) => Promise<void>;
  triggerSync: () => Promise<void>;
  cancelSync: () => Promise<void>;
  setSyncProgress: (progress: SyncProgressDto | null) => void;
  setSyncDeletionGuardOpen: (open: boolean) => void;
  loadSyncPendingDeletions: () => Promise<void>;
  resolveSyncDeletionGuard: (decision: 'allow' | 'keep' | 'cancel') => Promise<void>;
  loadSyncHistory: (limit?: number) => Promise<void>;
  clearSyncHistory: () => Promise<void>;
  loadSyncKeychainStatus: () => Promise<void>;
  dismissSyncRecoveryKey: () => void;
  selectAgentThread: (threadId: string) => void;
  setActiveProjectFilter: (project: string | null) => void;
  loadAiConfig: () => Promise<void>;
  setAiConfig: (config: AiConfigDto) => void;
  loadAutomations: () => Promise<void>;
  setScheduledList: (list: ScheduleListDto) => void;
  setWebhookState: (state: WebhookListDto) => void;
  openSettingsSection: (section: SettingsSectionId) => Promise<void>;
  clearPreferredSettingsSection: () => void;
  setSettingsMobileSection: (section: SettingsSectionId | null) => void;
  setSettingsSearchOpen: (open: boolean) => void;
  /** Navigates straight to Extensions with the built-in Gym plugin panel focused. */
  openGymShortcut: () => Promise<void>;
  clearPreferredExtensionId: () => void;
  sendAgentMessage: (params: {
    threadId?: string;
    message?: string;
    project?: string;
    model?: string;
    mode?: AgentMode;
    approvalDecision?: { approvalId: string; decision: 'once' | 'always' | 'reject' };
    agentId?: string;
    notesAccess?: boolean;
    envMode?: 'local' | 'worktree' | 'scratch' | 'notes';
    baseBranch?: string;
    targetDeviceId?: string;
    deliveryMode?: 'send' | 'queue' | 'steer';
    sessionOptions?: Record<string, string>;
    /**
     * What was open when the message was written, for one that had to wait in line. The message's own
     * thread is opened only while that still is (`openedThread`).
     */
    openedAtSend?: OpenConversation | null;
    /**
     * Called once the thread that has the message, or was just made, is in the list: maybe long
     * before the call answers, while the reply is still coming. Not `isTaken`: the agent runs on a
     * paired computer, and the message is on its way there. The call answers when it is there, and
     * fails with the reason when it cannot be sent: then the thread does not keep it.
     */
    onThread?: (threadId: string, isTaken: boolean) => void;
  }) => Promise<void>;
  acpSetupNotice: string | null;
  clearAcpSetupNotice: () => void;
  setThreadNotesAccess: (
    threadId: string,
    notesAccess: boolean,
  ) => Promise<AcpThreadNotesAccessDto | null>;
  delegateAgentThread: (args: AcpThreadDelegateArgs) => Promise<AcpThreadSendResultDto | null>;
  activeAiStream: ActiveAiStreamState | null;
  cancelActiveAiStream: () => Promise<void>;
  forkAgentThread: (
    threadId: string,
    fromMessageId?: string,
    title?: string,
  ) => Promise<AgentThread | null>;
  renameAgentThread: (threadId: string, title: string) => Promise<AgentThread | null>;
  deleteAgentThread: (threadId: string) => Promise<boolean>;
  recordAgentTurn: (params: AgentsRecordTurnParams) => Promise<AgentThread | null>;
  /**
   * Applies an approved proposal. An edit is written only while the note still reads as the
   * proposal's `before` (or `options.baseContent`, the note's text the user chose to apply over):
   * when it changed, nothing is written, the note's current text goes into `aiChangeConflicts`
   * and the result is `false`. A new note is never written over one already there: in the browser
   * that is a conflict too, whatever `options.baseContent` says.
   */
  applyAiProposedChange: (
    threadId: string,
    messageId: string,
    change: AgentProposedChange,
    options?: { baseContent?: string },
  ) => Promise<boolean>;
  /** Proposals whose note changed after they were made: change id → the note's current text. */
  aiChangeConflicts: Record<string, string>;
  /** Reads the note of a conflicting proposal again, to diff against what it is now. */
  refreshAiChangeConflict: (change: AgentProposedChange) => Promise<void>;
  rejectAiProposedChange: (
    threadId: string,
    messageId: string,
    changeId: string,
  ) => Promise<void>;
  answerAiQuestion: (
    threadId: string,
    messageId: string,
    answer: { optionId?: string; customAnswer?: string; displayLabel: string },
  ) => Promise<void>;
  chatSidePaneOpen: boolean;
  setChatSidePaneOpen: (open: boolean) => void;
  /** The thread or the new chat (`newPaneChat`) of that pane; `null`: the thread open in Agents. */
  chatPaneThreadId: string | null;
  setChatPaneThreadId: (id: string | null) => void;
  toggleChatSidePane: () => void;
  aiReportTarget: AiReportTarget | null;
  openAiReportDialog: (target: AiReportTarget) => void;
  closeAiReportDialog: () => void;
  mediaPlayer: GlobalMediaTrack | null;
  playGlobalMedia: (track: GlobalMediaTrack) => void;
  setMediaFullscreenOpen: (open: boolean) => void;
  updateGlobalMediaTranscript: (path: string, segments: SpeechSegmentDto[]) => void;
  closeGlobalMedia: () => void;
  dictationOpen: boolean;
  dictationTarget: 'editor' | 'chat';
  startDictation: (target?: 'editor' | 'chat') => void;
  stopDictation: () => void;
  // Milestone 9B: User Macros & Plugin/Extension UX
  userMacros: UserMacroEntry[];
  /** Why the file of the user's macros cannot be read: only the built-in ones are listed. */
  macrosFileProblem: string | null;
  loadUserMacros: () => Promise<UserMacroEntry[]>;
  saveUserMacro: (params: MacrosSaveParams) => Promise<UserMacroEntry | null>;
  deleteUserMacro: (id: string) => Promise<boolean>;
  expandMacro: (
    source: string,
    opts?: { pagePath?: string; pageTitle?: string; selection?: string },
  ) => Promise<MacrosExpandResult>;
  macroDialog:
    | {
        mode: 'manage';
        initialQuery?: string;
        initialMacroId?: string;
      }
    | {
        mode: 'extension';
        reason: 'approve' | 'off' | 'error' | 'unknown';
        subject: string;
        extensionId?: string;
        extensionName?: string;
        extensionPath?: string;
        errorText?: string;
      }
    | null;
  openMacroManager: (opts?: { initialQuery?: string; initialMacroId?: string }) => void;
  openExtMacroDialog: (opts: {
    reason: 'approve' | 'off' | 'error' | 'unknown';
    subject: string;
    extensionId?: string;
    extensionName?: string;
    extensionPath?: string;
    errorText?: string;
  }) => void;
  closeMacroDialog: () => void;
  extensionApprovalTarget: ExtensionApprovalTarget | null;
  openExtensionApproval: (extensionId: string, path?: string) => void;
  openEphemeralPluginApproval: (pending: PendingEphemeralApprovalDto) => void;
  closeExtensionApproval: () => void;
  extensionQuestion: (ExtensionQuestionDto & { defaultValue?: string; isWasm?: boolean }) | null;
  extensionQuestionNative: ExtensionQuestionNativeContext | null;
  openExtensionQuestion: (
    q: ExtensionQuestionDto & { defaultValue?: string; isWasm?: boolean },
    nativeCtx?: ExtensionQuestionNativeContext,
  ) => void;
  answerExtensionQuestion: (payload: {
    cancelled?: boolean;
    text?: string;
    choice?: string;
    formValues?: Record<string, unknown>;
  }) => Promise<void>;
  closeExtensionQuestion: () => void;
  extensionSettingsTarget: { extensionId: string; extensionName?: string } | null;
  openExtensionSettings: (extensionId: string, extensionName?: string) => void;
  closeExtensionSettings: () => void;
  extensionContributions: ExtensionContributionDto[];
  loadExtensionContributions: () => Promise<ExtensionContributionDto[]>;
  activateExtensionContribution: (
    item: ExtensionContributionDto,
    ctx?: ContributionContext,
  ) => Promise<string | null>;
  loadExtensions: () => Promise<void>;
  /** `loadExtensions` for a caller that goes on with the list it has when that fails. */
  refreshExtensionList: () => Promise<void>;
  /**
   * Has the app's Luau VM follow the notebook's extensions when it has to: the palette's commands
   * and views, the items and the theme of a page's code are known only once the VM ran it.
   * `changed`: something of them changed though the same ones are on.
   */
  followLuauExtensions: (options?: { changed?: boolean }) => void;
  toggleExtension: (id: string, enabled: boolean) => Promise<void>;
  bypassViewReplacement: (builtin: string) => void;
  /** `options.page`: the page the command is run on (`ctx.page`), else the page on screen. */
  runExtensionCommand: (
    extensionId: string,
    commandId: string,
    options?: { page?: string },
  ) => Promise<void>;
  loadProjects: () => Promise<void>;
  loadBackups: () => Promise<void>;
  createBackup: () => Promise<void>;
  saveBackupsConfig: (patch: BackupsSaveConfigParams) => Promise<BackupsListResult | null>;
  deleteBackup: (backupName: string) => Promise<BackupsDeleteResult | null>;
  restoreBackupFromFile: (params: BackupsRestoreFromFileParams) => Promise<BackupsRestoreResult | null>;
  runScheduledBackup: () => Promise<BackupsRunScheduledResult | null>;
  loadIoFormats: () => Promise<void>;
  loadIoCapabilities: () => Promise<void>;
  previewExportPlan: (params: {
    format: string;
    scope: 'page' | 'vault';
    pageId?: string;
  }) => Promise<void>;
  loadFlashcards: () => Promise<void>;
  reviewFlashcard: (cardId: string, rating: FlashcardRating) => Promise<void>;
  undoLastFlashcardReview: () => Promise<boolean>;
  loadFlashcardsStats: () => Promise<void>;
  loadFlashcardsSettings: () => Promise<void>;
  saveFlashcardsSettings: (patch: FlashcardsSaveSettingsParams) => Promise<FlashcardsSettingsDto | null>;
  fitFlashcardsFsrs: (params?: FlashcardsFitParams) => Promise<FlashcardsFitResult | null>;
  loadHabits: () => Promise<void>;
  toggleHabit: (habitId: string, date?: string) => Promise<void>;
  createHabit: (params: HabitsCreateParams) => Promise<HabitEntry | null>;
  updateHabit: (params: HabitsUpdateParams) => Promise<HabitEntry | null>;
  deleteHabit: (habitId: string) => Promise<boolean>;
  logHabit: (params: HabitsLogParams) => Promise<HabitEntry | null>;
  loadGymSummary: (weeks?: number) => Promise<void>;
  /** The unit and rest time are the extension's `unit` and `rest` settings on this device. */
  setGymUnit: (unit: GymUnit) => Promise<void>;
  setGymRest: (seconds: number) => Promise<void>;
  logGymSet: (params: GymLogSetParams) => Promise<GymMutationResult | null>;
  startGymPlan: (params: GymStartPlanParams) => Promise<GymMutationResult | null>;
  toggleGymExercise: (params: GymToggleExerciseParams) => Promise<GymMutationResult | null>;
  logGymWeight: (params: GymLogWeightParams) => Promise<GymMutationResult | null>;
  loadCanvas: (canvasId?: string) => Promise<void>;
  /**
   * Writes the board. With `base` (the one it was made from) the shell merges it into what its file
   * has by now, and answers both; without it the board there is replaced. With `vaultPath` nothing is
   * written while another notebook is open (code `other_vault`).
   */
  saveCanvas: (
    canvas: CanvasDocument,
    options?: { base?: CanvasDocument; vaultPath?: string },
  ) => Promise<CanvasDocument | null>;
  /** Reads the board on the screen again: its file, or one it shows, may have changed. */
  followCanvas: () => Promise<void>;
  setActiveBasePath: (path: string | null) => void;
  loadConflicts: () => Promise<void>;
  resolveConflict: (
    conflictId: string,
    choice: ConflictResolutionChoice,
    mergedContent?: string,
  ) => Promise<void>;
  setAppearance: (params: AppearanceParams) => Promise<void>;
  resetLook: () => Promise<void>;
  loadUiLayout: () => Promise<UiLayoutSnapshot | null>;
  updateUiLayout: (patch: UiLayoutPatch) => Promise<UiLayoutSnapshot | null>;
  resetUiLayout: () => Promise<UiLayoutSnapshot | null>;
  loadHotkeys: () => Promise<HotkeyBindingDto[]>;
  setHotkey: (commandId: string, keys: string | null) => Promise<HotkeyBindingDto[]>;
  resetAllHotkeys: () => Promise<HotkeyBindingDto[]>;
  refreshExtensions: () => Promise<void>;
  setBorderlessSheet: (enabled: boolean) => void;
  /** Applies the stored zoom, as the shell starts. */
  restoreUiZoom: () => void;
  setUiZoom: (zoom: number) => void;
  setArrivedFromPage: (origin: { id: string; title: string } | null) => void;
  setPendingCommentQuote: (quote: string | null) => void;
  setPendingCommentBlock: (block: PendingCommentBlock | null) => void;
  setCommentsBlockFilter: (filter: CommentsBlockFilter | null) => void;
  setPendingAgentPrompt: (prompt: string | null) => void;
  requestInlineEncrypt: (pageId: string, text: string) => void;
  clearPendingInlineEncrypt: () => void;
  updateSettings: (patch: Partial<AppSettingsSnapshot>) => Promise<void>;
  /**
   * These three leave the open notebook. When the user stays with a text of a Source editor that
   * cannot be saved, nothing is done: `false`, or `null` from `deleteVault`.
   */
  openVault: (path: string) => Promise<boolean>;
  createVault: (name: string, path: string) => Promise<boolean>;
  deleteVault: (path: string, deleteFiles?: boolean) => Promise<VaultDeleteResult | null>;
  openDocsVault: (options?: {
    toggle?: boolean;
    language?: UiLanguage;
    silent?: boolean;
  }) => Promise<void>;
  toggleDocsVault: () => Promise<void>;
  previewReplace: (params: RpcParams<'replace.preview'>) => Promise<ReplacePreviewResult>;
  applyReplace: (params: RpcParams<'replace.apply'>) => Promise<ReplaceApplyResult | null>;
  /**
   * Puts back what `replace.apply` wrote (its `undoToken`), in the pages that still hold it.
   * Fails with `not_found` when another replace or another notebook came since.
   */
  undoReplace: (token: string) => Promise<ReplaceUndoResult | null>;
  loadAttachments: (kind?: AttachmentFilterKind, query?: string) => Promise<void>;
  loadLockStatus: () => Promise<void>;
  lockVault: () => Promise<void>;
  unlockVault: (
    passphrase: string,
    options?: { biometricVerified?: boolean },
  ) => Promise<LockUnlockResult>;
  configureAppLock: (params: LockConfigureParams) => Promise<{ ok: boolean; error?: string }>;
  reportLockActivity: (event: Exclude<LockActivityEvent, 'encryptedNotes'>) => Promise<void>;
  /** Asks whether the open encrypted notes' time is over, and tells of their use here. */
  askEncryptedNotesLock: () => Promise<void>;
  loadPageEncryptionStatus: (pageId: string) => Promise<void>;
  unlockEncryptedNote: (pageId: string, password: string) => Promise<EncryptionUnlockNoteResult>;
  lockEncryptedNote: (pageId?: string) => Promise<void>;
  encryptNote: (
    pageId: string,
    password: string,
    hint?: string,
  ) => Promise<EncryptionNoteTransformResult>;
  decryptNotePermanently: (
    pageId: string,
    password: string,
  ) => Promise<EncryptionNoteTransformResult>;
  encryptInlinePassage: (
    params: RpcParams<'encryption.encryptInline'>,
  ) => Promise<EncryptionEncryptInlineResult | null>;
  decryptInlinePassage: (
    params: RpcParams<'encryption.decryptInline'>,
  ) => Promise<EncryptionDecryptInlineResult>;
  loadNotifications: () => Promise<void>;
  markAllNotificationsRead: () => Promise<void>;
  loadTrash: () => Promise<void>;
  restoreTrashItem: (trashPath: string) => Promise<void>;
  deleteTrashPermanent: (trashPath: string) => Promise<void>;
  emptyTrash: () => Promise<void>;
  loadPageHistory: (pageId: string) => Promise<void>;
  readPageHistorySnapshot: (pageId: string, snapshotId: string) => Promise<void>;
  restorePageHistorySnapshot: (pageId: string, snapshotId: string) => Promise<void>;
  clearActiveHistoryRead: () => void;
  loadCleanupScan: () => Promise<void>;
  /**
   * Moves files of the clean-up to the trash. `false`: nothing was moved, as something that may use
   * them cannot be read by now, and `evenIfUncertain` was not said.
   */
  trashCleanupItems: (paths: string[], evenIfUncertain: boolean) => Promise<boolean>;
  loadPeriodicNotes: (period?: PeriodicKind) => Promise<void>;
  openPeriodicNote: (period: PeriodicKind, date?: string) => Promise<void>;
  loadTemplates: () => Promise<void>;
  createPageFromTemplate: (templatePath: string, title: string, folder?: string) => Promise<void>;
  saveTemplateFromPage: (pageId: string, templateName: string) => Promise<boolean>;
  loadStatsSummary: (pageId?: string) => Promise<void>;
  setActivePageStats: (stats: PageStatsDto | null) => void;
  loadPageQr: (
    pageId: string,
    options?: { blockIndex?: number; format?: 'plain' | 'markdown' },
  ) => Promise<void>;
  encodeQrText: (title: string, text: string) => Promise<import('@/rpc').PageQrResult | null>;
  receiveQrText: (
    params: import('@/rpc').QrReceiveParams,
  ) => Promise<import('@/rpc').QrReceiveResult | null>;
  analyzeCsvMemory: (
    params: import('@/rpc').IoAnalyzeCsvParams,
  ) => Promise<import('@/rpc').IoCsvAnalysisResult | null>;
  importMemoryFiles: (
    params: import('@/rpc').IoImportFilesParams,
  ) => Promise<import('@/rpc').IoImportFilesResult | null>;
  exportSinglePage: (
    params: import('@/rpc').IoExportPageParams,
  ) => Promise<import('@/rpc').IoExportPageResult | null>;
  clearPageQr: () => void;

  toggleSidebar: () => void;
  toggleInspector: () => void;
  toggleStackedTabs: () => void;
  toggleSplitDirection: () => void;
  setRestrictedMode: (enabled: boolean) => void;
  setInspectorTab: (tab: InspectorTab) => void;
  toggleFocusMode: () => void;
  setFocusMode: (on: boolean) => void;
  setMobileDrawerOpen: (open: boolean) => void;
  setMobileInspectorOpen: (open: boolean) => void;
  setPaletteOpen: (open: boolean) => void;
  setSwitcherOpen: (open: boolean) => void;
  setShortcutsOpen: (open: boolean) => void;
  setConflictModalOpen: (open: boolean) => void;
  setVaultSwitcherOpen: (open: boolean) => void;
  setFolderModal: (modal: FolderModalState) => void;
  setGlobalReplaceOpen: (open: boolean) => void;
  setNotificationsOpen: (open: boolean) => void;
  setIntroOpen: (open: boolean, rerun?: boolean) => void;
  setComponentGalleryOpen: (open: boolean) => void;
  setStartScreenOpen: (open: boolean, reason?: StartScreenReason) => void;
  setPendingNotebookStyle: (mode: 'outline' | 'document') => void;
  refreshRecentVaults: () => Promise<void>;
  openOrCreateVault: (
    path: string,
    options?: { applyPendingStyle?: boolean; name?: string },
  ) => Promise<void>;
  setLogsOpen: (open: boolean) => void;
  openQuickCapture: (initialText?: string) => void;
  closeQuickCapture: () => void;
  setTrayPreviewOpen: (open: boolean) => void;
  loadDesktopSettings: () => Promise<DesktopSettingsDto | null>;
  saveDesktopSettings: (patch: DesktopSettingsPatch) => Promise<DesktopSettingsDto | null>;
  loadIpcStatus: () => Promise<IpcStatusDto | null>;
  setIpcEnabled: (enabled: boolean) => Promise<IpcStatusDto | null>;
  checkForUpdates: (opts?: { silent?: boolean }) => Promise<AppUpdateStatusDto | null>;
  dismissUpdateLater: () => void;
  skipUpdateVersion: (version: string) => Promise<void>;
  unskipUpdateVersion: () => Promise<void>;
  startGlobalTimer: (params: {
    id?: string;
    kind: 'rest' | 'quick';
    subject: string;
    durationSeconds: number;
    originDestination?: DestinationKind;
  }) => string;
  addTimerSeconds: (id: string, seconds: number) => void;
  toggleTimerPause: (id: string) => void;
  stopGlobalTimer: (id: string) => void;
  restartGlobalTimer: (id: string) => void;
  dismissGlobalTimer: (id: string) => void;
  markGlobalTimerDone: (id: string) => void;
  selectPrimaryTimer: (id: string) => void;
  hydrateExtensionTimers: () => Promise<void>;
  applyExtensionTimersEvent: (event: ExtTimersEventDto) => void;
  handleExtensionNotifyEvent: (event: ExtNotificationEventDto) => void;
  setMaintenanceModalOpen: (open: boolean) => void;
  openMaintenanceTab: (tab: MaintenanceTab) => Promise<void>;
  setTemplatePickerOpen: (open: boolean) => void;
  setAppLockModalOpen: (open: boolean) => void;
  openInSplitPane: (pageId: string) => Promise<void>;
  /** Answers `false` when the user stays with a text of its Source that cannot be saved. */
  closeSplitPane: () => Promise<boolean>;
  swapSplitPane: () => Promise<void>;
  pushToSidebarStack: (pageIdOrTitle: string) => Promise<void>;
  toggleStackCard: (pageId: string) => void;
  removeFromSidebarStack: (pageId: string) => void;
  clearSidebarStack: () => void;
  parseNaturalDate: (phrase: string, locale?: UiLanguage) => Promise<DatesParseResult | null>;
  toggleVimMode: (enabled?: boolean) => Promise<void>;
  /**
   * `pageId` says whose text it is: without it the engine takes it for an encrypted note's.
   * `isAwaited`: an answer that nobody waits for any more is ignored (it would set the mode).
   */
  feedVimKey: (
    params: VimFeedParams & { pageId: string },
    isAwaited?: () => boolean,
  ) => Promise<VimFeedResult | null>;
  resetVimMode: (mode?: string) => Promise<void>;
  loadPageComments: (pageId: string) => Promise<void>;
  addPageComment: (params: CommentsAddParams) => Promise<void>;
  resolvePageComment: (pageId: string, commentId: string, resolved: boolean) => Promise<void>;
  deletePageComment: (pageId: string, commentId: string) => Promise<void>;
  loadThemePages: () => Promise<void>;
  applyThemePage: (themePath?: string) => Promise<void>;
  setThemePagesModalOpen: (open: boolean) => void;
  loadDrawings: () => Promise<void>;
  /**
   * The drawing file at `path`; `null` when there is none. Rejects, with why in the error's
   * `code`, when a file is there and cannot be read as a drawing.
   */
  readDrawing: (path: string) => Promise<DrawingSceneDto | null>;
  saveDrawing: (params: DrawingSaveParams) => Promise<DrawingSaveResult | null>;
  importExcalidraw: (
    sourcePath: string,
    targetName?: string,
  ) => Promise<DrawingImportExcalidrawResult | null>;
  openDrawingBoard: (options?: {
    path?: string | null;
    insertIntoPageId?: string | null;
    draftId?: string | null;
    fresh?: boolean;
  }) => void;
  closeDrawingBoard: () => void;
  openScanView: (options?: { insertIntoPageId?: string }) => void;
  closeScanView: () => void;
  loadSpellConfig: () => Promise<SpellConfigResult | null>;
  setSpellConfig: (patch: SpellSetConfigParams) => Promise<SpellConfigResult | null>;
  checkSpelling: (text: string, languages?: string[]) => Promise<SpellCheckResult | null>;
  checkSpellingBatch: (
    texts: string[],
    languages?: string[],
  ) => Promise<SpellCheckBatchResult | null>;
  /**
   * Up to five corrections of `word` (`spell.suggest`, in the spelling languages), for the
   * spelling popover; empty with spell checking off. Rejects when they could not be asked for.
   */
  suggestSpelling: (word: string) => Promise<string[]>;
  addSpellWord: (word: string) => Promise<SpellConfigResult | null>;
  ignoreSpellWord: (word: string) => Promise<SpellConfigResult | null>;
  loadWritingPresets: () => Promise<WritingPresetDto[]>;
  runWritingAssistant: (
    payload: AiWritingArgs,
    options?: { signal?: AbortSignal },
  ) => Promise<AiWritingResultDto>;
  openWritingDialog: (opts: {
    pageId?: string;
    blockId?: string;
    sourceText: string;
    scope: 'block' | 'selection';
    pageContext?: string;
    onApplyReplace?: (text: string) => void;
    onApplyInsertBelow?: (text: string) => void;
  }) => void;
  closeWritingDialog: () => void;
  listBlockRefs: (params?: {
    pageId?: string;
    query?: string;
    limit?: number;
  }) => Promise<EditorBlockRefDto[]>;
  listPageHeadings: (params?: {
    pageTitle?: string;
    query?: string;
  }) => Promise<EditorHeadingRefDto[]>;
  evaluateInputRule: (
    text: string,
    cursor: number,
    sourceMode?: boolean,
  ) => Promise<EditorInputRuleResult | null>;
  /**
   * `editor.pasteHtml`: the Markdown of HTML pasted from the clipboard (`htmlPaste.ts`). Throws
   * when the shell cannot be asked or fails, so the editor can say it kept the plain text.
   */
  pasteHtml: (html: string, text: string) => Promise<EditorPasteHtmlResult>;
  /** Rejects when nothing was written, with the reason. */
  mutateTable: (
    pageId: string,
    tableIndex: number,
    op: TableOp,
  ) => Promise<TableMutateResult | null>;
  exportTableCsv: (
    pageId: string,
    tableIndex: number,
    separator?: string,
  ) => Promise<TableExportCsvResult | null>;
  loadJournalDayContext: (date?: string) => Promise<JournalDayContextResult | null>;
  loadPagesMeta: (query?: string) => Promise<PageMetaEntry[]>;
  runPagesBulkAction: (params: PagesBulkActionParams) => Promise<PagesBulkActionResult | null>;
  renameTag: (oldTag: string, newTag: string) => Promise<TagsRenameResult | null>;
  loadTagBlocks: (tag: string, limit?: number, offset?: number) => Promise<TagsBlocksResult>;
  loadSavedSearches: () => Promise<SavedSearchDto[]>;
  saveSearch: (params: SearchSaveParams) => Promise<SavedSearchDto[]>;
  deleteSavedSearch: (id: string) => Promise<SavedSearchDto[]>;
  pushToast: (toast: ToastItem) => void;
  dismissToast: (id: string) => void;
}

export interface PendingDerivedRefresh {
  timer: ReturnType<typeof setTimeout>;
  client: BrulionClient;
  vaultPath: string;
  pageId: string;
  encryptionLockRevision: number;
}

export interface InFlightEditorCommand {
  vaultPath: string;
  absorbed: boolean;
}

export interface PendingOwnEditorEvent {
  vaultPath: string;
  expiresAt: number;
}

export interface ReconcileDisabledTabsOptions {
  /**
   * When true, ensure the shown view matches the resulting enabled active tab (used when
   * reacting to tab selection, tab closing, page deletion, or initial bootstrap). When false,
   * only navigate if the active tab itself was closed/disabled or the shown view is disabled.
   */
  alignActiveView?: boolean;
}

export type StoreSetter = (
  partial:
    | AppState
    | Partial<AppState>
    | ((state: AppState) => AppState | Partial<AppState>),
) => void;

export interface SuspendedDrawingBoard {
  vaultPath: string;
  draftId: string | null;
  activeDrawingPath: string | null;
  drawingInsertTargetPageId: string | null;
  /** What brings it back: the app's unlock, or that of the note it is drawn for. */
  until: 'app' | 'note';
}

/**
 * What a lock of encrypted notes makes of the work that holds a secret and is not in a note yet: a
 * comment being written, a drawing, a text that could not be saved. When the time was over it is
 * hidden until the note is unlocked (`hide`): the user did nothing, and was told nothing. A lock by
 * hand, and that of the app, drops it (`drop`). Only the one by hand drops the draft of a quick
 * capture as well (`captureDraft.ts`).
 */
export type SecretDrafts = 'hide' | 'drop' | 'drop by hand';
