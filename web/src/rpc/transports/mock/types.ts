import type {
  AccentName,
  AgentThread,
  AppSettingsSnapshot,
  AttachmentItem,
  BackupEntry,
  BookmarkItemDto,
  BootstrapResult,
  CalendarItem,
  CanvasDocument,
  CleanupItemDto,
  CodeProjectSummary,
  CommandEntry,
  CommentItemDto,
  CommentListResult,
  ConflictEntry,
  CssSnippetDto,
  DrawingSceneDto,
  EditorBlock,
  ExtensionSummary,
  FlashcardItem,
  FlashcardOcclusionImage,
  FlashcardsSettingsDto,
  GraphConfigDto,
  GymCatalogExerciseDto,
  GymPlanDto,
  GymSummaryResult,
  GymUnit,
  GymWeighInDto,
  GymWorkoutDto,
  HabitEntry,
  HistoryEntryDto,
  IoFormatEntry,
  LinkedDevice,
  LockStatus,
  NoteMode,
  NotificationItem,
  OutlineStyle,
  PageDetail,
  PeriodicNoteSummary,
  RecentVault,
  RichBaseBlock,
  RpcMethodName,
  RpcParams,
  RpcResult,
  SavedTaskQuery,
  ShellEvent,
  SyncStatus,
  TabItem,
  TaskCounts,
  VaultPropertySummaryDto,
  WorkspaceLayoutDto,
  TaskItem,
  TasksListParams,
  ThemePageDto,
  ThemeMode,
  TrashItemDto,
  UiDensity,
  UiLanguage,
  UpcomingReminder,
} from '../../protocol';

/**
 * Shared types for the mock RPC transport submodules.
 */
export interface MockTransportOptions {
  language?: UiLanguage;
  dark?: boolean;
  outlineStyle?: OutlineStyle;
  seedConflictStatus?: boolean;
  startLocked?: boolean;
  platform?: BootstrapResult['platform'];
}

/**
 * Stateful in-memory mock backend for browser dev/preview and Vitest.
 * Mirrors the exact Rust RPC contract and emits real `ShellEvent`s on state changes.
 */

export type MockHandlerMap = {
  [M in RpcMethodName]: (params: RpcParams<M>) => RpcResult<M> | Promise<RpcResult<M>>;
};

export interface UndoSnapshot {
  blocks: EditorBlock[];
  content: string;
  mode: NoteMode;
}

export interface MockEncryptedNote {
  password: string;
  hint: string;
  plaintext: string;
}

export interface MockInlineSecret {
  password: string;
  plaintext: string;
  hint: string;
  hidden: boolean;
}

export interface MockContext {
  options: MockTransportOptions;
  call: <M extends RpcMethodName>(method: M, params: RpcParams<M>) => Promise<RpcResult<M>>;
  subscribe: (listener: (event: ShellEvent) => void) => () => void;
  dispose: () => void;
  emit: (event: ShellEvent) => void;
  settings: AppSettingsSnapshot;
  mockVaultConfig: { journalsFolder: string; journalFileFormat: string; journalTemplate: string; weeklyFolder: string; weeklyFileFormat: string; weeklyTemplate: string; monthlyFolder: string; monthlyFileFormat: string; monthlyTemplate: string; templatesFolder: string; attachmentsFolder: string; newPagesFolder: string; defaultReminderTime: string; weekStartsOn: number; journalMode: "outline" | "document"; pageMode: "outline" | "document"; saveObsidianSettings: boolean; followsOutsideLinks: boolean; skippedOutsideLinks: boolean; adoptedFromObsidian: string[]; warnings: string[]; journalPreview: string; weeklyPreview: string; monthlyPreview: string; };
  mockLayout: { dslText: string; sidebarHidden: boolean; sidebarSections: Array<{ id: string; visible: boolean; separatorAfter: boolean; }>; railItems: Array<{ id: string; visible: boolean; separatorAfter: boolean; }>; railExpands: boolean; bottomNavTabs: Array<string>; moreHidden: string[]; tabBar: boolean; layoutFollowsNotebook: boolean; warnings: string[]; availableMoreIds: Array<string>; maxBottomTabs: number; };
  mockExtSources: Map<string, string>;
  mockExtApprovals: Map<string, { hash: string; source: string; }>;
  mockExtSettings: Map<string, Record<string, unknown>>;
  mockQuestionSerial: number;
  mockQuestion: { serial: number; asks: "habit"; } | { serial: number; asks: "exercise"; } | { serial: number; asks: "set"; exercise: string; } | null;
  mockUserMacros: Array<{ id: string; name: string; trigger: string; body: string; description: string; builtIn: boolean; updatedAtMs: number; }>;
  mockSettingRowsFor: (extId: string) => { extensionId: string; title: string; rows: Array<{ value: unknown; key: string; kind: "heading" | "toggle" | "number" | "text" | "choice"; label: string; description: string; placeholder: string; unit: string; defaultValue: unknown; min?: number; max?: number; step?: number; choices: Array<{ value: string; label: string; }>; }>; };
  mockCheckSetting: (extId: string, key: string, value: unknown) => void;
  mockInstalledSemantic: Set<string>;
  mockInstalledWhisper: Set<string>;
  mockSemanticIndexed: number;
  mockOcrIndexed: number;
  mockSpellEnabled: boolean;
  mockSpellLangs: Array<string>;
  mockSpellDict: Set<string>;
  mockSpellIgnored: Set<string>;
  mockCheckSpellText: (text: string) => Array<{ from: number; to: number; word: string; }>;
  mockSavedSearches: Array<{ id: string; name: string; query: string; semantic: boolean; createdAt: string; }>;
  vaultOpen: boolean;
  vaultPath: string;
  vaultName: string;
  isDocsVault: boolean;
  previousUserVaultPath: string | null;
  savedUserPages: Map<string, PageDetail> | null;
  recentVaults: Array<RecentVault>;
  syncStatus: SyncStatus;
  nextAlarm: UpcomingReminder;
  pages: Map<string, PageDetail>;
  undoStacks: Map<string, Array<UndoSnapshot>>;
  redoStacks: Map<string, Array<UndoSnapshot>>;
  replaceUndo: { token: string; pages: { before: PageDetail; after: string; }[]; } | null;
  pushUndoSnapshot: (page: PageDetail) => void;
  tasks: Array<TaskItem>;
  calendarItems: Array<CalendarItem>;
  devices: Array<LinkedDevice>;
  threads: Array<AgentThread>;
  tabs: Array<TabItem>;
  activeTabId: string;
  recentCommandIds: Array<string>;
  idCounter: number;
  customFolders: Array<{ id: string; name: string; path: string; }>;
  validateRelativeFolderPath: (raw: string) => string;
  resolveMockFolder: (rawFolderId: string) => { id: string; name: string; path: string; };
  extensions: Array<ExtensionSummary>;
  backupsEnabled: boolean;
  backupsFolder: string;
  backupsKeep: number;
  backupsInterval: "off" | "daily" | "weekly";
  backupsSkipIfUnchanged: boolean;
  backupsLastAt: string | undefined;
  backupSeq: number;
  backups: Array<BackupEntry>;
  importFormats: Array<IoFormatEntry>;
  exportFormats: Array<IoFormatEntry>;
  seedProjects: Array<Omit<CodeProjectSummary, "openThreads">>;
  trashRecords: Array<{ item: TrashItemDto; page?: PageDetail; }>;
  historyStore: Map<string, Array<{ entry: HistoryEntryDto; content: string; }>>;
  recordPageHistory: (pageId: string, content: string, reason: string) => void;
  cleanupOrphanAttachments: Array<CleanupItemDto>;
  periodicEntries: Array<PeriodicNoteSummary>;
  templateStore: Map<string, { path: string; name: string; content: string; }>;
  mockVimMode: string;
  mockVimPending: string;
  mockComments: Map<string, Array<CommentItemDto>>;
  buildMockCommentList: (pageId: string) => CommentListResult;
  activeThemePath: string | undefined;
  mockThemePages: Array<ThemePageDto>;
  mockDrawings: Map<string, DrawingSceneDto>;
  mockDrawingVersion: number;
  flashcardsReviewedToday: number;
  flashcardsSettings: FlashcardsSettingsDto;
  savedTaskQueries: Array<SavedTaskQuery>;
  mockGymUnit: () => GymUnit;
  mockGymRest: () => number;
  mockGymCatalog: Array<GymCatalogExerciseDto>;
  mockGymPlans: Array<GymPlanDto>;
  mockGymWorkouts: Array<GymWorkoutDto>;
  mockGymWeighIns: Array<GymWeighInDto>;
  buildMockGymSummary: (unit?: GymUnit) => GymSummaryResult;
  occlusionImages: Array<FlashcardOcclusionImage>;
  dueFlashcards: Array<FlashcardItem>;
  habits: Array<HabitEntry>;
  canvases: Map<string, CanvasDocument>;
  mockBases: Map<string, string>;
  mockPropertyTypes: Map<string, string>;
  mockBookmarks: Array<BookmarkItemDto>;
  mockSnippets: Map<string, CssSnippetDto>;
  mockHotkeys: Map<string, string>;
  mockWorkspaces: Map<string, WorkspaceLayoutDto>;
  mockGraphConfig: GraphConfigDto;
  buildMockBaseBlock: (path: string | undefined, yaml: string, viewIndex?: number) => RichBaseBlock;
  buildMockPropertySummaries: () => VaultPropertySummaryDto[];
  conflicts: Array<ConflictEntry>;
  mockPassphrase: string | null;
  lockEnabled: boolean;
  isLocked: boolean;
  encryptedVault: boolean;
  autoLockMinutes: number;
  lockOnBackground: boolean;
  lockHint: string | undefined;
  failedAttempts: number;
  retryUntilMs: number;
  inBackground: boolean;
  lastActivityMs: number;
  encryptedNotes: Map<string, MockEncryptedNote>;
  unlockedNotes: Set<string>;
  dismissedMissedIds: Set<string>;
  sessionKeyring: Map<string, string>;
  inlineSecrets: Map<string, MockInlineSecret>;
  revealedFragments: Map<string, string>;
  inlinePayloadSeq: number;
  makeMockPayload: () => string;
  buildInlineFragment: (payload: string, hint: string, hidden: boolean) => string;
  findMockInlineSpans: (content: string) => Array<{ index: number; start: number; end: number; hint: string; payload: string; hidden: boolean; }>;
  holdsSecrets: () => boolean;
  windowsHideDrafts: boolean;
  lockEveryNote: (byHand?: boolean) => void;
  setLocked: (locked: boolean) => void;
  buildLockStatus: () => LockStatus;
  attachments: Array<AttachmentItem>;
  notifications: Array<NotificationItem>;
  nextId: (prefix: string) => string;
  computeTaskCounts: () => TaskCounts;
  countAgents: () => { waitingCount: number; runningCount: number; };
  buildTree: () => RpcResult<"tree.list">;
  buildJournal: () => RpcResult<"journal.list">;
  buildTasksList: (p?: TasksListParams) => RpcResult<"tasks.list">;
  buildCommands: () => CommandEntry[];
  lookFields: () => { dark: boolean; newLook: boolean; accent: AccentName; outlineStyle: OutlineStyle; reduceMotion: boolean; themeMode: ThemeMode; customAccent: string; lightSurface: string; darkSurface: string; interfaceScale: number; density: UiDensity; uiFont: string; readingFont: string; monoFont: string; };
  getPageOrThrow: (pageId: string) => PageDetail;
  unwrittenDay: (pageId: string) => PageDetail | null;
  notePeriodicWritten: (path: string) => void;
  getPageOrUnwrittenDay: (pageId: string) => PageDetail;
}
