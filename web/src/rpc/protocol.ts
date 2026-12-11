/**
 * Typed RPC and Event protocol between the thin React web UI and the Rust backend
 * (Tauri v2 commands/events via `src-tauri`, `brulion-wasm`, or the dev/test mock backend).
 *
 * All notebook parsing, indexing, querying, task/calendar computation, editor state,
 * sync, encryption, themes, and AI live in Rust. The frontend only renders snapshots
 * and sends typed commands over this contract.
 *
 * Text positions (offsets, cursors, columns, and ranges) exchanged over this contract
 * are always in UTF-16 code units (JavaScript string indices) of the string the frontend
 * holds; `brulion-app-shell` converts to/from UTF-8 byte offsets at the RPC boundary.
 */

export type PlatformKind = 'linux' | 'macos' | 'windows' | 'android' | 'ios' | 'web';

export type UiLanguage = 'pl' | 'en' | 'de';

export type AccentName =
  | 'coral'
  | 'red'
  | 'blue'
  | 'green'
  | 'teal'
  | 'violet'
  | 'graphite'
  | 'custom';

export type ThemeMode = 'system' | 'light' | 'dark';

export type UiDensity = 'compact' | 'comfortable' | 'spacious';

export type ScreenSecurityMode = 'off' | 'whileLocked' | 'always';

export type OutlineStyle = 'dots' | 'lines';

export type NoteMode = 'outline' | 'document';

export type DestinationKind =
  | 'journal'
  | 'calendar'
  | 'tasks'
  | 'flashcards'
  | 'habits'
  | 'gym'
  | 'canvas'
  | 'bases'
  | 'allPages'
  | 'tags'
  | 'graph'
  | 'search'
  | 'attachments'
  | 'agents'
  | 'projects'
  | 'extensions'
  | 'settings'
  | 'page'
  | 'pdf'
  | 'webViewer';

export interface NavigateTarget {
  destination: DestinationKind;
  pageId?: string;
  blockId?: string;
  threadId?: string;
  project?: string;
  tag?: string;
  date?: string;
  canvasId?: string;
  baseId?: string;
  filePath?: string;
  url?: string;
  originTitle?: string;
  originTarget?: Omit<NavigateTarget, 'originTitle' | 'originTarget'>;
}

export interface RecentVault {
  name: string;
  path: string;
  lastOpened: string;
  syncLabel?: string;
  available?: boolean;
}

export interface VaultStatus {
  open: boolean;
  path: string;
  name: string;
  pageCount: number;
  recentVaults: RecentVault[];
  isDocsVault?: boolean;
  previousVaultPath?: string;
}

export interface VaultDeleteParams {
  path: string;
  deleteFiles?: boolean;
}

export interface VaultDeleteResult {
  deletedPath: string;
  filesDeleted: boolean;
  status: VaultStatus;
}

export interface VaultOpenDocsParams {
  toggle?: boolean;
  language?: UiLanguage;
}

export interface VaultDocsResult {
  isDocsVault: boolean;
  welcomePageId?: string;
  previousVaultPath?: string;
  status: VaultStatus;
}

export interface BootstrapResult {
  platform: PlatformKind;
  language: UiLanguage;
  themeCssVars: Record<string, string>;
  dark: boolean;
  newLook: boolean;
  accent: AccentName;
  outlineStyle: OutlineStyle;
  reduceMotion: boolean;
  themeMode?: ThemeMode;
  customAccent?: string;
  lightSurface?: string;
  darkSurface?: string;
  interfaceScale?: number;
  density?: UiDensity;
  uiFont?: string;
  readingFont?: string;
  monoFont?: string;
  vaultPath: string;
  vaultName: string;
  recentVaults: RecentVault[];
  isDocsVault?: boolean;
  previousVaultPath?: string;
}

export interface AppearanceParams {
  dark?: boolean;
  themeMode?: ThemeMode;
  newLook?: boolean;
  accent?: AccentName;
  customAccent?: string;
  lightSurface?: string;
  darkSurface?: string;
  outlineStyle?: OutlineStyle;
  reduceMotion?: boolean;
  interfaceScale?: number;
  density?: UiDensity;
  uiFont?: string;
  readingFont?: string;
  monoFont?: string;
}

export interface ThemeResponse {
  cssVars: Record<string, string>;
  dark: boolean;
  newLook: boolean;
  accent: AccentName;
  outlineStyle: OutlineStyle;
  reduceMotion: boolean;
  themeMode?: ThemeMode;
  customAccent?: string;
  lightSurface?: string;
  darkSurface?: string;
  interfaceScale?: number;
  density?: UiDensity;
  uiFont?: string;
  readingFont?: string;
  monoFont?: string;
  accentContrast?: number;
}

export interface TreePageRef {
  id: string;
  title: string;
  folderId: string;
  folderName: string;
  favorite?: boolean;
  openTasks: number;
  overdueTasks: number;
  updatedAt: string;
  isJournal?: boolean;
  encrypted?: boolean;
}

export interface TreeFolder {
  id: string;
  name: string;
  systemKind?: 'journals' | 'templates' | 'pages';
  pageCount: number;
  pages: TreePageRef[];
}

export interface TreeListResult {
  folders: TreeFolder[];
  favorites: TreePageRef[];
  recent: TreePageRef[];
  totalPages: number;
  openTasks: number;
  overdueTasks: number;
}

export interface FolderCreateParams {
  name: string;
  parentFolderId?: string;
}

export interface FolderCreateResult {
  folderId: string;
  folderName: string;
  path: string;
}

/** `page.followLink`: a clicked `[[target]]` written in `fromPageId`. */
export interface PageFollowLinkParams {
  /** As written: `Dom`, `Projekty/Dom`, `Dom#Kuchnia`, `Dom|alias`, a date. */
  target: string;
  /** The note the link is written in (relative targets resolve against its folder). */
  fromPageId?: string;
}

/** The note a followed link opens: the one it resolves to, or the new empty one made for it. */
export interface PageFollowLinkResult {
  pageId: string;
  title: string;
  /** The note did not exist and was created (empty, or a journal day from its template). */
  created: boolean;
}

export interface PageMoveParams {
  pageId: string;
  folderId: string;
}

export type MarginTickKind = 'reminder' | 'overdue' | 'agent' | 'conflict' | 'edit';

export interface MarginTick {
  kind: MarginTickKind;
  label: string;
  description: string;
  targetId?: string;
}

export type EditorBlockKind =
  | 'listItem'
  | 'paragraph'
  | 'heading'
  | 'code'
  | 'table'
  | 'quote'
  | 'callout'
  | 'rule'
  | 'html';

export interface EditorBlock {
  id: string;
  indent: number;
  text: string;
  /** What the block is in the Markdown (document mode draws paragraphs without bullets). */
  kind?: EditorBlockKind;
  /** A list item's marker as written: `-`, `*`, `+`, or an ordered `1.` / `2)`. */
  listMarker?: string;
  collapsed?: boolean;
  hiddenCount?: number;
  hasChildren?: boolean;
  isTask?: boolean;
  done?: boolean;
  due?: string;
  overdue?: boolean;
  reminder?: string;
  tags?: string[];
  links?: string[];
  ticks?: MarginTick[];
  blockId?: string;
  taskStatus?: 'todo' | 'doing' | 'done' | 'waiting' | 'later' | 'now' | 'cancelled' | string;
  priority?: 'a' | 'b' | 'c' | string;
  dueIso?: string;
  scheduled?: string;
  scheduledIso?: string;
  start?: string;
  startIso?: string;
  recurrence?: string;
  reminderIso?: string;
  reminderTime?: string;
  reminderAlarm?: boolean;
  taskId?: string;
  dependsOn?: string[];
  blocked?: boolean;
  line?: number;
}

export interface UpcomingReminder {
  id: string;
  title: string;
  time: string;
  countdown: string;
  isAlarm: boolean;
  pageId?: string;
  blockId?: string;
}

export interface TodaySummary {
  date: string;
  nextAlarm: UpcomingReminder | null;
  overdueCount: number;
  waitingAgentsCount: number;
}

export interface JournalDay {
  date: string;
  pageId: string;
  heading: string;
  shortDate: string;
  isToday: boolean;
  blocks: EditorBlock[];
}

export interface JournalListResult {
  days: JournalDay[];
  totalDaysWithNotes: number;
  todaySummary: TodaySummary;
}

export interface PageProperty {
  key: string;
  value: string;
  valueType?: string;
}

export interface PageDetail {
  id: string;
  title: string;
  folderId: string;
  folderName: string;
  mode: NoteMode;
  favorite: boolean;
  updatedAt: string;
  properties: PageProperty[];
  tags: string[];
  blocks: EditorBlock[];
  content: string;
  encrypted?: boolean;
  unlocked?: boolean;
  encryptionHint?: string;
}

export interface BacklinkItem {
  pageId: string;
  pageTitle: string;
  blockId: string;
  snippet: string;
  updatedAt: string;
}

export interface PageBacklinksResult {
  linked: BacklinkItem[];
  unlinked: BacklinkItem[];
  outgoing?: BacklinkItem[];
  outgoingUnlinked?: BacklinkItem[];
}

export interface OutlineHeading {
  id: string;
  level: 1 | 2 | 3;
  text: string;
}

export interface PageOutlineResult {
  items: OutlineHeading[];
}

export interface RichCalcLine {
  line: number;
  expression: string;
  label?: string;
  result?: string;
  error?: string;
}

export interface RichCalcBlock {
  index: number;
  startLine: number;
  source: string;
  lines: RichCalcLine[];
}

export interface RichInlineCalc {
  line: number;
  token: string;
  expression: string;
  result?: string;
  error?: string;
}

export interface RichTableCell {
  value: string;
  isFormula: boolean;
  error?: string;
}

export interface RichTableBlock {
  index: number;
  startLine: number;
  headers: string[];
  alignments?: string[];
  rows: string[][];
  evaluatedCells: RichTableCell[][];
  hasFormulas: boolean;
}

export type RichDataviewKind = 'table' | 'list' | 'task' | 'calendar' | 'error';

export interface RichCellValue {
  text: string;
  pageId?: string;
}

export interface RichDataviewItem {
  text: string;
  pageId?: string;
  groupLabel?: string;
  date?: string;
  done?: boolean;
}

export interface RichDataviewBlock {
  index: number;
  startLine: number;
  source: string;
  kind: RichDataviewKind;
  columns: string[];
  rows: RichCellValue[][];
  items: RichDataviewItem[];
  total: number;
  error?: string;
}

export interface RichDiagramBlock {
  index: number;
  startLine: number;
  source: string;
  svg?: string;
  error?: string;
}

export interface RichChartBlock {
  index: number;
  startLine: number;
  source: string;
  title?: string;
  description?: string;
  svg?: string;
  error?: string;
}

export type RichTransclusionKind = 'block' | 'page';

export interface RichTransclusion {
  kind: RichTransclusionKind;
  token: string;
  targetPageId?: string;
  targetTitle: string;
  snippet: string;
  found: boolean;
}

export interface PageRichBlocksResult {
  pageId: string;
  calcBlocks: RichCalcBlock[];
  inlineCalcs: RichInlineCalc[];
  tables: RichTableBlock[];
  dataviews: RichDataviewBlock[];
  diagrams: RichDiagramBlock[];
  charts: RichChartBlock[];
  transclusions: RichTransclusion[];
  bases?: RichBaseBlock[];
  footnotes?: PageFootnoteDto[];
}

export type EditorCommand =
  | { type: 'appendBlock'; text: string; indent?: number; isTask?: boolean }
  | { type: 'updateBlock'; blockId: string; text: string }
  | { type: 'toggleBlockFold'; blockId: string }
  | { type: 'toggleBlockTask'; blockId: string }
  | { type: 'setMode'; mode: NoteMode }
  | { type: 'replaceSource'; source: string }
  | {
      type: 'insertBlockAfter';
      afterBlockId: string;
      text?: string;
      indent?: number;
      isTask?: boolean;
    }
  | { type: 'splitBlock'; blockId: string; offset: number }
  | { type: 'mergeWithPrevious'; blockId: string }
  | { type: 'deleteBlock'; blockId: string }
  | { type: 'indentBlock'; blockId: string }
  | { type: 'outdentBlock'; blockId: string }
  | { type: 'moveBlock'; blockId: string; direction: 'up' | 'down' }
  | { type: 'moveBlockTo'; blockId: string; targetGap: number; targetDepth: number }
  | {
      type: 'moveRange';
      firstBlockId: string;
      lastBlockId: string;
      targetGap: number;
      targetDepth: number;
    }
  | { type: 'removeRange'; firstBlockId: string; lastBlockId: string }
  | { type: 'indentRange'; firstBlockId: string; lastBlockId: string }
  | { type: 'outdentRange'; firstBlockId: string; lastBlockId: string }
  | { type: 'setTaskStatus'; blockId: string; status: string }
  | { type: 'setBlockPriority'; blockId: string; priority: string }
  | {
      type: 'setBlockDate';
      blockId: string;
      kind: 'due' | 'scheduled' | 'start' | 'reminder' | 'recurrence' | string;
      date?: string;
      time?: string;
      alarm?: boolean;
      recurrence?: string;
    }
  | {
      type: 'setBlockDependency';
      blockId: string;
      action: 'add' | 'remove';
      dependencyId: string;
      targetBlockId?: string;
    }
  | { type: 'ensureBlockId'; blockId: string }
  | { type: 'undo' }
  | { type: 'redo' };

export interface EditorStateResult {
  pageId: string;
  mode: NoteMode;
  blocks: EditorBlock[];
  source: string;
}

export type TaskPriority = 'high' | 'medium' | 'low';

export type TaskSectionKey = 'overdue' | 'today' | 'tomorrow' | 'thisWeek' | 'later';

export type TaskFilter = 'all' | 'overdue' | 'today' | 'reminder' | 'done';

export type TaskStatusKind = 'todo' | 'doing' | 'waiting' | 'done' | 'cancelled';
export type TaskGroupBy = 'date' | 'page' | 'priority' | 'tag';
export type TaskSortBy = 'due' | 'priority' | 'page' | 'status';
export type TaskClockAction = 'start' | 'stop';
export type TasksTimeRange = 'today' | 'week' | 'month' | 'all';
export type TasksTimeGroup = 'day' | 'page' | 'tag' | 'task';

export interface TaskItem {
  id: string;
  text: string;
  done: boolean;
  status?: TaskStatusKind;
  section: TaskSectionKey;
  dueLabel?: string;
  dueDate?: string;
  scheduledDate?: string;
  overdue?: boolean;
  reminderLabel?: string;
  recurrenceLabel?: string;
  priority?: TaskPriority;
  tags: string[];
  pageId: string;
  pageTitle: string;
  folder?: string;
  clockedSeconds?: number;
  clockRunning?: boolean;
}

export interface TaskSection {
  key: TaskSectionKey;
  label?: string;
  dateRange?: string;
  items: TaskItem[];
}

export interface TaskPageOption {
  id: string;
  title: string;
  count: number;
}

export interface TaskCounts {
  all: number;
  open: number;
  overdue: number;
  today: number;
  reminder: number;
  done: number;
}

export interface TasksListParams {
  filter?: TaskFilter;
  query?: string;
  statuses?: TaskStatusKind[];
  priorities?: TaskPriority[];
  tags?: string[];
  pages?: string[];
  groupBy?: TaskGroupBy;
  sortBy?: TaskSortBy;
}

export interface TasksListResult {
  sections: TaskSection[];
  counts: TaskCounts;
  availableTags?: string[];
  availablePages?: TaskPageOption[];
  queryText?: string;
}

export interface TasksUpdateParams {
  taskId: string;
  due?: string;
  scheduled?: string;
  reminder?: string;
  alarm?: boolean;
  status?: TaskStatusKind;
  priority?: TaskPriority | 'none';
  clockAction?: TaskClockAction;
}

export interface TasksTimeSummaryParams {
  range?: TasksTimeRange;
  group?: TasksTimeGroup;
  filter?: TaskFilter;
  query?: string;
  statuses?: TaskStatusKind[];
  priorities?: TaskPriority[];
  tags?: string[];
  pages?: string[];
}

export interface TasksTimeRow {
  key: string;
  label: string;
  seconds: number;
  duration: string;
  tasks: number;
  path?: string;
  line?: number;
}

export interface TasksTimeSummaryResult {
  rows: TasksTimeRow[];
  totalSeconds: number;
  totalLabel: string;
  tasks: number;
}

export interface SavedTaskQuery {
  id: string;
  name: string;
  queryText: string;
  filter: TaskFilter;
  search: string;
  statuses: TaskStatusKind[];
  priorities: TaskPriority[];
  tags: string[];
  pages: string[];
  groupBy: TaskGroupBy;
  sortBy: TaskSortBy;
}

export interface TasksSaveQueryParams {
  id?: string;
  name: string;
  queryText?: string;
  filter?: TaskFilter;
  search?: string;
  statuses?: TaskStatusKind[];
  priorities?: TaskPriority[];
  tags?: string[];
  pages?: string[];
  groupBy?: TaskGroupBy;
  sortBy?: TaskSortBy;
}

export type CalendarViewMode = 'month' | 'week' | 'day' | 'agenda';

export type CalendarItemKind = 'event' | 'task' | 'reminder' | 'alarm' | 'overdue';

export interface CalendarItem {
  id: string;
  date: string;
  time?: string;
  title: string;
  kind: CalendarItemKind;
  pageId?: string;
  done?: boolean;
}

export interface CalendarRangeResult {
  start: string;
  end: string;
  today: string;
  items: CalendarItem[];
}

export interface SearchResult {
  id: string;
  pageId: string;
  pageTitle: string;
  folderName: string;
  kind: 'page' | 'block' | 'task' | 'journal';
  snippet: string;
  matchedTerms: string[];
  tags: string[];
  extraMatches: number;
  line?: number;
}

export interface SearchQueryResult {
  query: string;
  total: number;
  results: SearchResult[];
  explain?: string;
}

export interface TagEntry {
  name: string;
  count: number;
  parent?: string;
  pageIds: string[];
}

export interface TagsListResult {
  tags: TagEntry[];
}

export interface GraphNode {
  id: string;
  title: string;
  isToday?: boolean;
  isJournal?: boolean;
  kind?: string;
  groupColor?: string;
  mtime?: number;
  connections: number;
  x: number;
  y: number;
}

export interface GraphEdge {
  source: string;
  target: string;
}

export interface GraphColorGroupDto {
  query: string;
  color: string;
}

export interface GraphConfigDto {
  colorGroups: GraphColorGroupDto[];
  showTags: boolean;
  showAttachments: boolean;
  showOrphans: boolean;
  showArrows: boolean;
  centerStrength: number;
  repelStrength: number;
  linkStrength: number;
  linkDistance: number;
}

export interface GraphDataResult {
  nodes: GraphNode[];
  edges: GraphEdge[];
  colorGroups?: GraphColorGroupDto[];
  config?: GraphConfigDto;
}

export type CommandGroup = 'recent' | 'goTo' | 'create' | 'appearance' | 'actions';

export interface CommandEntry {
  id: string;
  title: string;
  description?: string;
  group: CommandGroup;
  shortcut?: string;
  keywords?: string[];
  acceptsArgument?: boolean;
  icon?: string;
}

export interface CommandsListResult {
  commands: CommandEntry[];
  recentIds: string[];
}

export interface CommandRunResult {
  ok: boolean;
  message?: string;
  navigate?: NavigateTarget;
}

export interface TabItem {
  id: string;
  title: string;
  target: NavigateTarget;
  pinned?: boolean;
}

export interface TabsState {
  tabs: TabItem[];
  activeTabId: string;
}

export type SyncStateKind = 'synced' | 'syncing' | 'conflict' | 'offline' | 'local';

export interface SyncStatus {
  state: SyncStateKind;
  lastSyncedAt: string;
  conflictCount: number;
  provider: string;
}

export type AgentThreadState = 'idle' | 'working' | 'waiting' | 'failed';

export type AgentMode = 'notes' | 'plan' | 'build';

export interface AgentPlanStep {
  id: string;
  label: string;
  status: 'pending' | 'active' | 'done' | 'waiting' | 'failed';
}

export interface AgentApproval {
  id: string;
  summary: string;
  reason: string;
  command: string;
  resolved?: 'once' | 'always' | 'reject';
}

export interface AgentProposedChange {
  id: string;
  pageId: string;
  title: string;
  action: 'edit' | 'create' | string;
  before: string;
  after: string;
  addedLines: number;
  removedLines: number;
  summary: string;
  status: 'pending' | 'applied' | 'rejected' | string;
}

export interface AgentQuestionOption {
  id: string;
  label: string;
  description?: string;
}

export interface AgentQuestionCard {
  id: string;
  prompt: string;
  options: AgentQuestionOption[];
  allowCustom: boolean;
  selectedOptionId?: string;
  customAnswer?: string;
}

export interface AgentDrawingPreview {
  id: string;
  title: string;
  svg: string;
  caption?: string;
}

export interface AgentMessage {
  id: string;
  role: 'user' | 'assistant';
  text: string;
  timestamp: string;
  thinking?: string;
  workLog?: string;
  plan?: AgentPlanStep[];
  approval?: AgentApproval;
  changedFiles?: string[];
  proposedChanges?: AgentProposedChange[];
  question?: AgentQuestionCard;
  drawings?: AgentDrawingPreview[];
}

export interface AgentThread {
  id: string;
  title: string;
  project: string;
  branch?: string;
  model: string;
  mode: AgentMode;
  state: AgentThreadState;
  updatedAgo: string;
  unread?: boolean;
  changedFilesCount: number;
  messages: AgentMessage[];
  parentThreadId?: string;
  forkFromMessageId?: string;
  branchLabel?: string;
  updatedAtMs?: number;
}

export interface AgentsForkParams {
  threadId: string;
  fromMessageId?: string;
  title?: string;
}

export interface AgentsRenameParams {
  threadId: string;
  title: string;
}

export interface AgentsDeleteParams {
  threadId: string;
}

export interface AgentsDeleteResult {
  deleted: boolean;
  threadId: string;
}

export interface AgentChangeStatusUpdate {
  messageId: string;
  changeId: string;
  status: 'applied' | 'rejected' | 'pending' | string;
}

export interface AgentQuestionAnswerUpdate {
  messageId: string;
  optionId?: string;
  customAnswer?: string;
}

export interface AgentsRecordTurnParams {
  threadId?: string;
  title?: string;
  project?: string;
  model?: string;
  mode?: AgentMode;
  userMessage?: string;
  assistantMessage?: string;
  thinking?: string;
  workLog?: string;
  changedFiles?: string[];
  proposedChanges?: AgentProposedChange[];
  question?: AgentQuestionCard;
  drawings?: AgentDrawingPreview[];
  changeStatusUpdate?: AgentChangeStatusUpdate;
  questionAnswerUpdate?: AgentQuestionAnswerUpdate;
}

export interface LinkedDevice {
  id: string;
  name: string;
  kind: 'desktop' | 'laptop' | 'phone';
  online: boolean;
  runningCount: number;
  waitingCount: number;
}

export interface AgentsListResult {
  threads: AgentThread[];
  waitingCount: number;
  runningCount: number;
  devices: LinkedDevice[];
}

export type ReminderSoundMode = 'default' | 'custom' | 'vibrate' | 'silent';

export interface ReminderSoundConfig {
  mode: ReminderSoundMode;
  uri: string;
  title: string;
}

export interface AppSettingsSnapshot {
  language: UiLanguage;
  dark: boolean;
  newLook: boolean;
  accent: AccentName;
  outlineStyle: OutlineStyle;
  reduceMotion: boolean;
  defaultNoteMode: NoteMode;
  remindersEnabled: boolean;
  snoozeMinutes: number;
  alarmRingMinutes: number;
  notifyMissed: boolean;
  backgroundCheckMinutes: number;
  reminderSound: ReminderSoundConfig;
  alarmSound: ReminderSoundConfig;
  themeMode?: ThemeMode;
  customAccent?: string;
  lightSurface?: string;
  darkSurface?: string;
  interfaceScale?: number;
  density?: UiDensity;
  uiFont?: string;
  readingFont?: string;
  monoFont?: string;
  editorSourceMode?: boolean;
  editorFont?: string;
  editorFontSize?: number;
  editorLineSpacing?: number;
  editorWidth?: string;
  taskStatusHistory?: boolean;
  wordCountShown?: boolean;
  typewriterScrolling?: boolean;
  pictureFrames?: boolean;
  lightPictureBacking?: boolean;
  codeLineNumbers?: boolean;
  webPicturesShown?: boolean;
  propertiesExpanded?: boolean;
  vimMode?: boolean;
  ocrEnabled?: boolean;
  ocrFormats?: string[];
  ocrLanguages?: string;
  semanticModel?: string;
  semanticAutoIndex?: boolean;
  whisperModel?: string;
  whisperLanguage?: string;
  whisperAutoTranscribe?: boolean;
  whisperLiveDictation?: boolean;
  extensionNotifications?: boolean;
  biometricUnlock?: boolean;
  screenSecurity?: ScreenSecurityMode;
  backgroundLockMinutes?: number;
  encryptionKeyTimeoutMinutes?: number;
  androidShareTargetMode?: 'journal' | 'newNote';
  androidShareImmediate?: boolean;
  androidBackgroundCheckEnabled?: boolean;
  androidBackgroundCheckMinutes?: number;
  androidAgentServiceEnabled?: boolean;
  androidNativeSpellcheck?: boolean;
  androidReminderRingtoneUri?: string;
  androidReminderRingtoneTitle?: string;
  androidAlarmRingtoneUri?: string;
  androidAlarmRingtoneTitle?: string;
  androidSafTreeUri?: string;
  androidSafFolderName?: string;
}

export interface ExtensionCommandSummary {
  id: string;
  title: string;
}

export interface ExtensionSummary {
  id: string;
  name: string;
  description: string;
  enabled: boolean;
  builtIn: boolean;
  trusted: boolean;
  customized?: boolean;
  commands: ExtensionCommandSummary[];
}

export interface BackupEntry {
  name: string;
  createdAt: string;
  sizeBytes: number;
  complete: boolean;
}

export type BackupIntervalKind = 'off' | 'daily' | 'weekly';

export interface BackupsListResult {
  enabled: boolean;
  folder: string;
  keep: number;
  interval?: BackupIntervalKind;
  skipIfUnchanged?: boolean;
  lastBackupAt?: string;
  backups: BackupEntry[];
}

export interface BackupsSaveConfigParams {
  enabled?: boolean;
  interval?: BackupIntervalKind;
  keep?: number;
  folder?: string;
  skipIfUnchanged?: boolean;
}

export interface BackupsDeleteResult {
  deleted: boolean;
  list: BackupsListResult;
}

export interface BackupsRunScheduledResult {
  decision: string;
  created: boolean;
  backup?: BackupEntry;
  message: string;
}

export interface BackupsRestoreFromFileParams {
  filePath: string;
  dryRun?: boolean;
  allowForeignVault?: boolean;
  createSafetyBackup?: boolean;
}

export interface IoFormatEntry {
  id: string;
  name: string;
  extensions: string[];
  description: string;
}

export interface IoFormatsResult {
  importFormats: IoFormatEntry[];
  exportFormats: IoFormatEntry[];
}

export interface IoExportPlanResult {
  fileCount: number;
  previewPath: string;
  summary: string;
}

export interface CodeProjectSummary {
  id: string;
  name: string;
  path: string;
  branch: string;
  dirtyCount: number;
  worktreeCount: number;
  openThreads: number;
}

export type FlashcardRating = 1 | 2 | 3 | 4;

export interface FlashcardDeckSummary {
  id: string;
  name: string;
  depth: number;
  totalCount: number;
  dueCount: number;
  newCount: number;
}

export interface FlashcardItem {
  id: string;
  deck: string;
  decks?: string[];
  front: string;
  back: string;
  pageId: string;
  intervalDays: number;
  reps: number;
  intervalPreviews?: number[];
  state?: 'new' | 'learning' | 'review' | string;
}

export interface FlashcardsDueResult {
  dueCount: number;
  reviewedToday: number;
  cards: FlashcardItem[];
  decks?: FlashcardDeckSummary[];
}

export interface FlashcardReviewResult {
  cardId: string;
  nextIntervalDays: number;
  remaining: number;
}

export interface FlashcardDayStats {
  date: string;
  again: number;
  hard: number;
  good: number;
  easy: number;
}

export interface FlashcardForecastDay {
  date: string;
  count: number;
}

export interface FlashcardsStatsResult {
  totalCards: number;
  dueCount: number;
  newCount: number;
  learningCount: number;
  reviewCount: number;
  reviewedToday: number;
  retention30dPct: number;
  totalReviews30d: number;
  streakDays: number;
  dailyReviews: FlashcardDayStats[];
  forecast7d: FlashcardForecastDay[];
  usingCustomWeights: boolean;
  loggedReviews: number;
  minReviewsForFit: number;
}

export interface FlashcardsSettingsDto {
  newPerDay?: number;
  desiredRetention?: number;
  tags: string[];
  singleLineSeparator: string;
  singleLineReversedSeparator: string;
  multilineSeparator: string;
  multilineReversedSeparator: string;
  multilineEndMarker?: string;
  clozeHighlights: boolean;
  clozeBold: boolean;
  clozeCurly: boolean;
  foldersAsDecks: boolean;
  typeAnswer: boolean;
  openRandomNote?: boolean;
  reviewTags?: string[];
  tagsToIgnore?: string[];
  noteTagsToIgnore?: string[];
  foldersToIgnore?: string[];
  clozePatterns?: string[];
  baseEase?: number;
  easyBonus?: number;
  lapsesIntervalChange?: number;
  maxNoteInterval?: number;
  loadBalance?: boolean;
  usingCustomWeights: boolean;
  fsrsWeights: number[];
}

export interface FlashcardsSaveSettingsParams {
  newPerDay?: number;
  desiredRetention?: number;
  tags?: string[];
  singleLineSeparator?: string;
  singleLineReversedSeparator?: string;
  multilineSeparator?: string;
  multilineReversedSeparator?: string;
  multilineEndMarker?: string;
  clozeHighlights?: boolean;
  clozeBold?: boolean;
  clozeCurly?: boolean;
  foldersAsDecks?: boolean;
  typeAnswer?: boolean;
  openRandomNote?: boolean;
  reviewTags?: string[];
  tagsToIgnore?: string[];
  noteTagsToIgnore?: string[];
  foldersToIgnore?: string[];
  clozePatterns?: string[];
  baseEase?: number;
  easyBonus?: number;
  lapsesIntervalChange?: number;
  maxNoteInterval?: number;
  loadBalance?: boolean;
}

export interface FlashcardsFitParams {
  fromDefaults?: boolean;
  resetToDefaults?: boolean;
}

export interface FlashcardsFitResult {
  fitted: boolean;
  saved: boolean;
  reset: boolean;
  cards: number;
  reviews: number;
  needed: number;
  lossBefore: number;
  lossAfter: number;
  improvementPct: number;
  weights: number[];
  summary: string;
}

export type HabitScheduleKind = 'daily' | 'timesPerWeek' | 'weekdays';
export type HabitKind = 'boolean' | 'numeric';
export type HabitLogState = 'done' | 'skipped' | 'clear';

export interface HabitEntry {
  id: string;
  name: string;
  targetPerWeek: number;
  streak: number;
  completedToday: boolean;
  last14Days: boolean[];
  scheduleKind?: HabitScheduleKind;
  weekdays?: number[];
  kind?: HabitKind;
  targetValue?: number;
  unit?: string;
  todayValue?: number;
  bestStreak?: number;
  completionRate30d?: number;
  completedDates?: string[];
  skippedDates?: string[];
  valuesByDate?: Record<string, number>;
}

export interface HabitsSummaryResult {
  today: string;
  habits: HabitEntry[];
}

export interface HabitsCreateParams {
  name: string;
  scheduleKind?: HabitScheduleKind;
  targetPerWeek?: number;
  weekdays?: number[];
  kind?: HabitKind;
  targetValue?: number;
  unit?: string;
  writeToMarkdown?: boolean;
}

export interface HabitsUpdateParams {
  habitId: string;
  name?: string;
  scheduleKind?: HabitScheduleKind;
  targetPerWeek?: number;
  weekdays?: number[];
  kind?: HabitKind;
  targetValue?: number;
  unit?: string;
}

export interface HabitsLogParams {
  habitId: string;
  date?: string;
  state?: HabitLogState;
  value?: number;
}

export type GymUnit = 'kg' | 'lb';

export interface GymSetDto {
  weight?: number;
  reps?: number;
  rpe?: number;
  bodyweight?: boolean;
  durationSec?: number;
  distanceKm?: number;
}

export interface GymExerciseEntryDto {
  id: string;
  name: string;
  pageId: string;
  line: number;
  done: boolean;
  rawSummary: string;
  sets: GymSetDto[];
  volume: number;
  est1rm?: number;
  lastWeight?: number;
  lastReps?: number;
  muscles: string[];
}

export interface GymWorkoutDto {
  date: string;
  pageId: string;
  title: string;
  planName?: string;
  restSeconds: number;
  exercises: GymExerciseEntryDto[];
  totalSets: number;
  totalVolume: number;
}

export interface GymPlanExerciseDto {
  name: string;
  targetSets: number;
  targetReps: number;
  suggestedWeight?: number;
  progressionStep: number;
}

export interface GymPlanDto {
  pageId: string;
  title: string;
  restSeconds: number;
  exercises: GymPlanExerciseDto[];
}

export interface GymProgressPointDto {
  date: string;
  topWeight: number;
  est1rm: number;
  volume: number;
  sets: number;
  summary: string;
}

export interface GymExerciseProgressDto {
  name: string;
  prWeight: number;
  pr1rm: number;
  sessions: number;
  lastDate: string;
  history: GymProgressPointDto[];
}

export interface GymMuscleWeekDto {
  weekLabel: string;
  sets: number;
  volume: number;
}

export interface GymVolumeRowDto {
  muscle: string;
  thisWeekSets: number;
  thisWeekVolume: number;
  avgWeeklySets: number;
  avgWeeklyVolume: number;
  weeks: GymMuscleWeekDto[];
}

export interface GymWeighInDto {
  date: string;
  weight: number;
  trend: number;
  bodyFatPct?: number;
  note: string;
  pageId: string;
}

export interface GymCatalogExerciseDto {
  id: string;
  name: string;
  primaryMuscles: string[];
  secondaryMuscles: string[];
  equipment: string;
  category: string;
  level: string;
  instructions: string[];
}

export interface GymSummaryParams {
  unit?: GymUnit;
  weeks?: number;
}

export interface GymSummaryResult {
  today: string;
  unit: GymUnit;
  todayWorkouts: GymWorkoutDto[];
  recentWorkouts: GymWorkoutDto[];
  plans: GymPlanDto[];
  progress: GymExerciseProgressDto[];
  volume: GymVolumeRowDto[];
  weighIns: GymWeighInDto[];
  catalog: GymCatalogExerciseDto[];
}

export interface GymLogSetParams {
  exercise: string;
  weight?: number;
  reps?: number;
  setsCount?: number;
  rpe?: number;
  bodyweight?: boolean;
  durationSec?: number;
  distanceKm?: number;
  unit?: GymUnit;
  done?: boolean;
  workoutTitle?: string;
  date?: string;
}

export interface GymStartPlanParams {
  planPageId: string;
  date?: string;
  unit?: GymUnit;
}

export interface GymToggleExerciseParams {
  pageId: string;
  line: number;
  done?: boolean;
}

export interface GymLogWeightParams {
  weight: number;
  unit?: GymUnit;
  bodyFatPct?: number;
  note?: string;
  date?: string;
}

export interface GymMutationResult {
  ok: boolean;
  pageId: string;
  summary: GymSummaryResult;
}

export interface CanvasNode {
  id: string;
  kind?: 'text' | 'file' | 'link' | 'group' | string;
  x: number;
  y: number;
  width: number;
  height: number;
  text: string;
  color?: string;
  pageId?: string;
  subpath?: string;
  url?: string;
  label?: string;
  background?: string;
  backgroundStyle?: string;
}

export interface CanvasEdge {
  id: string;
  fromNode: string;
  toNode: string;
  label?: string;
  fromSide?: string;
  toSide?: string;
  fromEnd?: string;
  toEnd?: string;
  color?: string;
}

export interface CanvasSummaryDto {
  id: string;
  path: string;
  title: string;
  nodeCount: number;
  edgeCount: number;
  updatedAt: string;
}

export interface CanvasListResult {
  canvases: CanvasSummaryDto[];
}

export interface PageFootnoteDto {
  id: string;
  index: number;
  text: string;
  inline: boolean;
  refLine: number;
  defLine?: number;
}

export interface BaseColumnDto {
  id: string;
  label: string;
  property: string;
  typeName: string;
  editable: boolean;
  summaryLabel?: string;
  summaryText?: string;
  sortKey?: string;
}

export interface BaseCellDto {
  text: string;
  markdown: string;
  empty: boolean;
  error: boolean;
  pageId?: string;
}

export interface BaseRowDto {
  path: string;
  title: string;
  cells: BaseCellDto[];
  cover?: string;
  coverKind?: string;
  date?: string;
  group?: number;
}

export interface BaseGroupDto {
  key: string;
  label: string;
  value: string;
  rows: number[];
  droppable: boolean;
  summaryTexts?: string[];
}

export interface BaseViewTabDto {
  index: number;
  name: string;
  kind: string;
}

export interface RichBaseBlock {
  index: number;
  startLine: number;
  title: string;
  path?: string;
  activeView: number;
  views: BaseViewTabDto[];
  kind: string;
  columns: BaseColumnDto[];
  rows: BaseRowDto[];
  groups: BaseGroupDto[];
  total: number;
  limited: boolean;
  groupProperty?: string;
  notice?: string;
  problems?: string[];
}

export interface BaseFileSummaryDto {
  path: string;
  name: string;
  viewCount: number;
  updatedAt: string;
}

export interface BasesListResult {
  bases: BaseFileSummaryDto[];
}

export interface BasesEvaluateParams {
  path?: string;
  yaml?: string;
  viewName?: string;
  viewIndex?: number;
  currentPageId?: string;
  month?: string;
}

export interface BasesEvaluateResult {
  path?: string;
  yaml: string;
  result: RichBaseBlock;
}

export interface BasesSaveParams {
  path?: string;
  yaml?: string;
  rowPageId?: string;
  property?: string;
  value?: string;
  valueType?: string;
}

export interface BasesSaveResult {
  ok: boolean;
  path?: string;
  message?: string;
}

export interface VaultPropertySummaryDto {
  key: string;
  valueType: string;
  count: number;
  pageIds: string[];
}

export interface PropertiesListResult {
  properties: VaultPropertySummaryDto[];
}

export interface PropertiesManageParams {
  action: 'setType' | 'rename' | 'delete' | string;
  key: string;
  newKey?: string;
  valueType?: string;
}

export interface PropertiesManageResult {
  ok: boolean;
  modifiedPages: number;
  properties: VaultPropertySummaryDto[];
}

export interface BookmarkItemDto {
  id: string;
  kind: 'file' | 'folder' | 'search' | 'group' | 'heading' | 'block' | string;
  title: string;
  path?: string;
  subpath?: string;
  query?: string;
  items?: BookmarkItemDto[];
}

export interface BookmarksListResult {
  items: BookmarkItemDto[];
}

export interface PageMergeResult {
  targetPage: PageDetail;
  updatedLinks: number;
  deletedSource: boolean;
}

export interface PageExtractResult {
  sourcePage: PageDetail;
  createdPage: PageDetail;
}

export interface PageRandomResult {
  pageId?: string;
  title?: string;
}

export interface PageLinkMentionResult {
  linked: boolean;
  sourcePageId: string;
}

export interface PageSaveAttachmentResult {
  path: string;
  embedMarkdown: string;
  sizeBytes: number;
}

export interface TemplatesInsertResult {
  expanded: string;
  cursorOffset?: number;
}

export interface CssSnippetDto {
  name: string;
  enabled: boolean;
  css: string;
  source: string;
}

export interface SnippetsListResult {
  snippets: CssSnippetDto[];
}

export interface HotkeyBindingDto {
  commandId: string;
  keys: string;
}

export interface HotkeysListResult {
  bindings: HotkeyBindingDto[];
}

export interface WorkspaceLayoutDto {
  name: string;
  stateJson: string;
  updatedAt: string;
}

export interface WorkspacesListResult {
  workspaces: WorkspaceLayoutDto[];
}

export interface FormatConvertParams {
  normalizeYamlProperties?: boolean;
  linksToWikilinks?: boolean;
  wikilinksToMarkdown?: boolean;
  dryRun?: boolean;
}

export interface FormatConvertResult {
  modifiedPages: number;
  changes: number;
  dryRun: boolean;
  samplePaths: string[];
}

export interface BackupsRestoreResult {
  ok: boolean;
  dryRun: boolean;
  restoredFiles: number;
  trashedFiles: number;
  addedFiles?: number;
  overwrittenFiles?: number;
  foreignVault?: boolean;
  safetyBackupName?: string;
  message: string;
}

export interface CanvasDocument {
  id: string;
  title: string;
  nodes: CanvasNode[];
  edges: CanvasEdge[];
}

export type ConflictResolutionChoice = 'local' | 'remote' | 'both' | 'merged';

export type ConflictHunkKind = 'ok' | 'conflict';

export interface ConflictHunkDto {
  kind: ConflictHunkKind;
  lines?: string[];
  base?: string[];
  local?: string[];
  remote?: string[];
}

export interface ConflictEntry {
  id: string;
  path: string;
  localUpdatedAt: string;
  remoteUpdatedAt: string;
  localPreview: string;
  remotePreview: string;
  basePreview?: string;
  localContent?: string;
  remoteContent?: string;
  baseContent?: string;
  hunks?: ConflictHunkDto[];
}

export interface ReplaceSample {
  line: number;
  before: string;
  after: string;
}

export interface ReplaceFileMatch {
  pageId: string;
  pageTitle: string;
  count: number;
  samples: { line: number; before: string; after: string }[];
}

export interface ReplacePreviewResult {
  totalMatches: number;
  files: ReplaceFileMatch[];
}

export interface ReplaceApplyResult {
  replacedCount: number;
  modifiedPages: number;
}

export type AttachmentKind = 'image' | 'pdf' | 'audio' | 'other';
export type AttachmentFilterKind = 'all' | AttachmentKind;

export interface AttachmentReference {
  pageId: string;
  pageTitle: string;
}

export interface AttachmentItem {
  id: string;
  path: string;
  name: string;
  kind: AttachmentKind;
  sizeBytes: number;
  updatedAt: string;
  referencedBy: AttachmentReference[];
  previewUrl?: string;
  pageCount?: number;
  ocrSnippet?: string;
}

export interface AttachmentsListResult {
  items: AttachmentItem[];
  totalBytes: number;
}

export interface LockStatus {
  enabled: boolean;
  locked: boolean;
  encryptedVault: boolean;
  autoLockMinutes: number;
  configured: boolean;
  pinConfigured: boolean;
  idleTimeoutMinutes: number;
  lockOnBackground: boolean;
  retryAfterMs: number;
  failedAttempts: number;
  hint?: string;
  keyringCount: number;
}

export interface LockUnlockResult {
  unlocked: boolean;
  error?: string;
  retryAfterMs: number;
  failedAttempts: number;
  message?: string;
}

export interface LockConfigureParams {
  currentPassphrase?: string;
  newPassphrase?: string;
  removePin?: boolean;
  idleTimeoutMinutes?: number;
  lockOnBackground?: boolean;
  hint?: string;
}

export type LockActivityEvent = 'activity' | 'background' | 'foreground' | 'tick';

export interface InlineEncryptedSpanDto {
  index: number;
  start: number;
  end: number;
  hint: string;
  version: string;
  hidden: boolean;
  decryptedText?: string;
}

export interface EncryptionStatusResult {
  pageId: string;
  path: string;
  isEncryptedNote: boolean;
  isUnlocked: boolean;
  hint: string;
  inlineSpans: InlineEncryptedSpanDto[];
  keyringCount: number;
}

export interface EncryptionUnlockNoteResult {
  ok: boolean;
  page?: PageDetail;
  error?: string;
  keyringCount: number;
}

export interface EncryptionLockNoteResult {
  ok: boolean;
  keyringCount: number;
}

export interface EncryptionNoteTransformResult {
  ok: boolean;
  pageId: string;
  path: string;
  page?: PageDetail;
  error?: string;
}

export interface EncryptionEncryptInlineResult {
  ok: boolean;
  fragment: string;
  page: PageDetail;
}

export interface EncryptionDecryptInlineResult {
  ok: boolean;
  plaintext?: string;
  page?: PageDetail;
  error?: string;
}

export type NotificationKind = 'reminder' | 'sync' | 'agent' | 'backup' | 'system';

export interface NotificationItem {
  id: string;
  kind: NotificationKind;
  title: string;
  body: string;
  timestamp: string;
  read: boolean;
  target?: NavigateTarget;
}

export interface NotificationsListResult {
  unreadCount: number;
  items: NotificationItem[];
}

// ---- Wave 7A: Vault Lifecycle (Trash, History, Cleanup), Periodic, Templates, Stats & QR --------

export interface TrashItemDto {
  trashPath: string;
  originalPath: string;
  title: string;
  deletedAt: string;
  sizeBytes: number;
}

export interface TrashListResult {
  items: TrashItemDto[];
}

export interface TrashRestoreResult {
  restoredPath: string;
  pageId?: string;
}

export interface TrashDeleteResult {
  ok: boolean;
}

export interface TrashEmptyResult {
  removedCount: number;
}

export interface HistoryEntryDto {
  id: string;
  timestampMs: number;
  sizeBytes: number;
  reason: string;
}

export interface HistoryListResult {
  pageId: string;
  path: string;
  entries: HistoryEntryDto[];
}

export type DiffLineKind = 'context' | 'added' | 'removed';

export interface DiffLineDto {
  kind: DiffLineKind;
  text: string;
  oldLine?: number;
  newLine?: number;
}

export interface HistoryReadResult {
  snapshotId: string;
  content: string;
  currentContent: string;
  diffLines: DiffLineDto[];
}

export type CleanupItemKind = 'attachment' | 'orphanPage';

export interface CleanupItemDto {
  path: string;
  title: string;
  kind: CleanupItemKind;
  sizeBytes: number;
}

export interface CleanupScanResult {
  items: CleanupItemDto[];
  totalBytes: number;
}

export interface CleanupTrashResult {
  trashedCount: number;
  trashedPaths: string[];
}

export type PeriodicKind = 'weekly' | 'monthly';

export interface PeriodicNoteSummary {
  period: PeriodicKind;
  date: string;
  label: string;
  path: string;
  exists: boolean;
  pageId?: string;
}

export interface PeriodicListResult {
  currentWeekly: PeriodicNoteSummary;
  currentMonthly: PeriodicNoteSummary;
  weekly: PeriodicNoteSummary[];
  monthly: PeriodicNoteSummary[];
}

export interface PeriodicOpenResult {
  pageId: string;
  path: string;
  label: string;
  period: PeriodicKind;
  created: boolean;
}

export interface TemplateEntryDto {
  path: string;
  name: string;
  preview: string;
}

export interface TemplatesListResult {
  templates: TemplateEntryDto[];
}

export interface TemplateCreatePageResult {
  pageId: string;
  path: string;
}

export interface TemplateSaveFromPageResult {
  templatePath: string;
  name: string;
}

export interface PageStatsDto {
  pageId: string;
  title: string;
  words: number;
  characters: number;
  charactersNoSpaces: number;
  readingMinutes: number;
  lines: number;
  openTasks: number;
  doneTasks: number;
  outgoingLinks: number;
  backlinks: number;
}

export interface VaultStatsDto {
  totalPages: number;
  totalJournalDays: number;
  totalWords: number;
  totalChars: number;
  totalCharsNoSpaces: number;
  totalReadingMinutes: number;
  totalTasksOpen: number;
  totalTasksDone: number;
  totalTags: number;
  totalAttachments: number;
  currentJournalStreakDays: number;
  longestJournalStreakDays: number;
}

export interface StatsSummaryResult {
  page?: PageStatsDto;
  vault: VaultStatsDto;
}

export interface QrPartDto {
  index: number;
  total: number;
  size: number;
  rows: string[];
}

export interface PageQrResult {
  pageId: string;
  title: string;
  truncated: boolean;
  parts: QrPartDto[];
}

export interface QrEncodeParams {
  title: string;
  text: string;
  maxPartBytes?: number;
}

export interface QrReceiveParams {
  text: string;
  title?: string;
  target?: 'page' | 'journal';
}

export interface QrReceiveResult {
  ok: boolean;
  pageId: string;
  path: string;
  title: string;
}

export interface IoMemoryFileDto {
  path: string;
  contentBase64: string;
}

export interface CsvColumnOptionsDto {
  property: string;
  kind: string;
}

export interface CsvImportOptionsDto {
  mode?: 'pages' | 'table';
  encoding?: string;
  separator?: string;
  header?: boolean;
  titleColumn?: string;
  titleTemplate?: string;
  folderTemplate?: string;
  bodyColumn?: string;
  listSeparator?: string;
  base?: boolean;
  attachments?: boolean;
  columns?: Record<string, CsvColumnOptionsDto>;
}

export interface CsvColumnInfoDto {
  name: string;
  property: string;
  inferred: string;
  kind: string;
  listSeparator: string;
  attachments: boolean;
  filled: number;
  sample: string;
}

export interface CsvFileAnalysisDto {
  path: string;
  name: string;
  encoding: string;
  encodingDetected: boolean;
  separator: string;
  header: boolean;
  columns: CsvColumnInfoDto[];
  rows: string[][];
  rowCount: number;
  titleColumn: string;
  bodyColumn: string;
  titles: string[];
  samplePage: string;
  truncated: boolean;
}

export interface IoAnalyzeCsvParams {
  files: IoMemoryFileDto[];
  flavor?: 'generic' | 'airtable';
  options?: CsvImportOptionsDto;
}

export interface IoCsvAnalysisResult {
  files: CsvFileAnalysisDto[];
  warnings: string[];
}

export interface IoImportFilesParams {
  importerId: string;
  files: IoMemoryFileDto[];
  targetFolder?: string;
  dryRun?: boolean;
  csvOptions?: CsvImportOptionsDto;
}

export interface IoImportFilesResult {
  importerId: string;
  dryRun: boolean;
  importedPages: number;
  importedAssets: number;
  skipped: number;
  samplePaths: string[];
  warnings: string[];
  targetFolder: string;
}

export interface IoExportPageParams {
  pageId: string;
  format: string;
  paperSize?: 'a4' | 'letter' | 'legal' | 'a5';
  marginMm?: number;
  includeToc?: boolean;
  pageNumbers?: boolean;
  password?: string;
  passwordHint?: string;
}

export interface IoExportPageResult {
  format: string;
  fileName: string;
  mimeType: string;
  sizeBytes: number;
  contentBase64: string;
  protected: boolean;
  warnings: string[];
}

// ---- Wave 9: Natural-Language Dates, Vim Mode, Comments, Theme Pages & SVG Drawings ----

export interface DatesParseParams {
  phrase: string;
  locale?: UiLanguage;
}

export interface DatesParseResult {
  matched: boolean;
  isoDate?: string;
  time?: string;
  label: string;
  markdownToken: string;
  reminderToken: string;
  alarmToken: string;
}

export interface VimFeedParams {
  text: string;
  line: number;
  column: number;
  mode?: string;
  key: string;
  ctrl?: boolean;
  alt?: boolean;
  shift?: boolean;
}

export interface VimPositionDto {
  line: number;
  column: number;
}

export interface VimFeedResult {
  text: string;
  line: number;
  column: number;
  mode: string;
  selectionStart?: VimPositionDto;
  selectionEnd?: VimPositionDto;
  statusText: string;
  commandBuffer: string;
  handled: boolean;
  message?: string;
}

export interface VimResetParams {
  mode?: string;
}

export interface VimResetResult {
  mode: string;
}

export interface CommentItemDto {
  id: string;
  pageId: string;
  author: string;
  body: string;
  createdAt: string;
  parentId?: string;
  quote?: string;
  resolved: boolean;
}

export interface CommentThreadDto {
  root: CommentItemDto;
  replies: CommentItemDto[];
  resolved: boolean;
}

export interface CommentListResult {
  pageId: string;
  openCount: number;
  threads: CommentThreadDto[];
}

export interface CommentsAddParams {
  pageId: string;
  body: string;
  author?: string;
  parentId?: string;
  quote?: string;
}

export interface CommentsResolveParams {
  pageId: string;
  commentId: string;
  resolved: boolean;
}

export interface CommentsDeleteParams {
  pageId: string;
  commentId: string;
}

export interface ThemePageDto {
  path: string;
  pageId: string;
  name: string;
  description?: string;
  tokenCount: number;
  issues: string[];
  cssVariables: Record<string, string>;
}

export interface ThemesListResult {
  activeThemePath?: string;
  pages: ThemePageDto[];
}

export interface ThemesApplyParams {
  themePath?: string;
}

export interface ThemesApplyResult {
  activeThemePath?: string;
  appliedTokens: number;
  cssVariables: Record<string, string>;
}

export interface DrawingSummaryDto {
  path: string;
  name: string;
  isExcalidraw: boolean;
  elementCount: number;
  sizeBytes: number;
}

export interface DrawingListResult {
  drawings: DrawingSummaryDto[];
}

export interface DrawingPointDto {
  x: number;
  y: number;
  pressure?: number;
}

export type DrawingElementKind = 'freedraw' | 'rect' | 'ellipse' | 'line' | 'arrow' | 'text';

export interface DrawingElementDto {
  id: string;
  kind: DrawingElementKind;
  x: number;
  y: number;
  width: number;
  height: number;
  points: DrawingPointDto[];
  strokeColor: string;
  fillColor?: string;
  strokeWidth: number;
  text?: string;
  svgPath?: string;
  opacity?: number;
  strokeDash?: 'solid' | 'dashed' | 'dotted';
  rotation?: number;
  groupId?: string;
  highlighter?: boolean;
}

export interface DrawingSceneDto {
  path: string;
  width: number;
  height: number;
  darkBacking: boolean;
  elements: DrawingElementDto[];
  paperPattern?: 'blank' | 'dots' | 'grid' | 'ruled' | 'isometric';
  paperSpacing?: number;
  backdropPath?: string;
  backdropPage?: number;
  backdropOpacity?: number;
}

export interface DrawingSaveParams {
  path?: string;
  name?: string;
  width: number;
  height: number;
  darkBacking: boolean;
  elements: DrawingElementDto[];
  insertIntoPageId?: string;
  paperPattern?: 'blank' | 'dots' | 'grid' | 'ruled' | 'isometric';
  paperSpacing?: number;
  backdropPath?: string;
  backdropPage?: number;
  backdropOpacity?: number;
}

export interface DrawingSaveResult {
  path: string;
  sizeBytes: number;
  elementCount: number;
}

export interface DrawingImportExcalidrawParams {
  sourcePath: string;
  targetName?: string;
}

export interface DrawingImportExcalidrawResult {
  path: string;
  elementCount: number;
}

export interface RpcMethods {
  'app.bootstrap': { params: Record<string, never>; result: BootstrapResult };
  'theme.getCssVariables': {
    params: {
      dark?: boolean;
      newLook?: boolean;
      accent?: AccentName;
      customAccent?: string;
      lightSurface?: string;
      darkSurface?: string;
    };
    result: ThemeResponse;
  };
  'theme.setAppearance': { params: AppearanceParams; result: ThemeResponse };
  'theme.resetLook': { params: Record<string, never>; result: ThemeResponse };
  'vault.open': { params: { path: string }; result: VaultStatus };
  'vault.create': { params: { name: string; path: string }; result: VaultStatus };
  'vault.close': { params: Record<string, never>; result: { closed: boolean } };
  'vault.delete': { params: VaultDeleteParams; result: VaultDeleteResult };
  'vault.openDocs': { params: VaultOpenDocsParams; result: VaultDocsResult };
  'vault.status': { params: Record<string, never>; result: VaultStatus };
  'tree.list': { params: Record<string, never>; result: TreeListResult };
  'folder.create': { params: FolderCreateParams; result: FolderCreateResult };
  'journal.list': {
    params: { limit?: number; beforeDate?: string };
    result: JournalListResult;
  };
  'page.read': { params: { pageId: string }; result: PageDetail };
  'page.write': {
    params: { pageId: string; content: string; title?: string };
    result: PageDetail;
  };
  'page.create': {
    params: { title?: string; folderId?: string; mode?: NoteMode };
    result: PageDetail;
  };
  'page.followLink': { params: PageFollowLinkParams; result: PageFollowLinkResult };
  'page.rename': { params: { pageId: string; title: string }; result: PageDetail };
  'page.move': { params: PageMoveParams; result: PageDetail };
  'page.delete': {
    params: { pageId: string };
    result: { deleted: boolean; pageId: string };
  };
  'page.backlinks': { params: { pageId: string }; result: PageBacklinksResult };
  'page.outline': { params: { pageId: string }; result: PageOutlineResult };
  'page.richBlocks': { params: { pageId: string }; result: PageRichBlocksResult };
  'page.toggleFavorite': {
    params: { pageId: string };
    result: { pageId: string; favorite: boolean };
  };
  'page.setProperty': {
    params: { pageId: string; key: string; value: string; valueType?: string };
    result: { properties: PageProperty[] };
  };
  'page.deleteProperty': {
    params: { pageId: string; key: string };
    result: { properties: PageProperty[] };
  };
  'editor.open': {
    params: { pageId: string; mode?: NoteMode };
    result: EditorStateResult;
  };
  'editor.command': {
    params: { pageId: string; command: EditorCommand };
    result: EditorStateResult;
  };
  'editor.blocks': { params: { pageId: string }; result: EditorStateResult };
  'tasks.list': {
    params: TasksListParams;
    result: TasksListResult;
  };
  'tasks.toggle': {
    params: { taskId: string; done?: boolean };
    result: { task: TaskItem; counts: TaskCounts };
  };
  'tasks.add': {
    params: {
      text: string;
      due?: string;
      reminder?: string;
      alarm?: boolean;
      priority?: TaskPriority;
      pageId?: string;
      journalDate?: string;
    };
    result: { task: TaskItem; counts: TaskCounts };
  };
  'calendar.range': {
    params: { start: string; end: string; view?: CalendarViewMode };
    result: CalendarRangeResult;
  };
  'search.query': {
    params: {
      query: string;
      semantic?: boolean;
      limit?: number;
      caseSensitive?: boolean;
      regex?: boolean;
      sort?: string;
    };
    result: SearchQueryResult;
  };
  'tags.list': { params: Record<string, never>; result: TagsListResult };
  'graph.data': {
    params: {
      centerPageId?: string;
      query?: string;
      depth?: number;
      includeTags?: boolean;
      includeMissing?: boolean;
      includeAttachments?: boolean;
      includeOrphans?: boolean;
      incoming?: boolean;
      outgoing?: boolean;
      neighborLinks?: boolean;
    };
    result: GraphDataResult;
  };
  'commands.list': { params: { query?: string }; result: CommandsListResult };
  'commands.run': {
    params: { commandId: string; argument?: string };
    result: CommandRunResult;
  };
  'tabs.state': { params: Record<string, never>; result: TabsState };
  'tabs.open': {
    params: { target: NavigateTarget; title?: string; activate?: boolean; replace?: boolean };
    result: TabsState;
  };
  'tabs.close': { params: { tabId: string }; result: TabsState };
  'tabs.select': { params: { tabId: string }; result: TabsState };
  'sync.status': { params: Record<string, never>; result: SyncStatus };
  'sync.trigger': { params: Record<string, never>; result: SyncStatus };
  'agents.list': { params: Record<string, never>; result: AgentsListResult };
  'agents.send': {
    params: {
      threadId?: string;
      message?: string;
      project?: string;
      model?: string;
      mode?: AgentMode;
      approvalDecision?: { approvalId: string; decision: 'once' | 'always' | 'reject' };
    };
    result: { thread: AgentThread };
  };
  'agents.fork': {
    params: AgentsForkParams;
    result: { thread: AgentThread };
  };
  'agents.rename': {
    params: AgentsRenameParams;
    result: { thread: AgentThread };
  };
  'agents.delete': {
    params: AgentsDeleteParams;
    result: AgentsDeleteResult;
  };
  'agents.recordTurn': {
    params: AgentsRecordTurnParams;
    result: { thread: AgentThread };
  };
  'settings.get': { params: Record<string, never>; result: AppSettingsSnapshot };
  'settings.set': {
    params: { patch: Partial<AppSettingsSnapshot> };
    result: AppSettingsSnapshot;
  };
  'extensions.list': {
    params: Record<string, never>;
    result: { extensions: ExtensionSummary[] };
  };
  'extensions.toggle': {
    params: { id: string; enabled: boolean };
    result: { extension: ExtensionSummary };
  };
  'extensions.runCommand': {
    params: { extensionId: string; commandId: string };
    result: { ok: boolean; message?: string };
  };
  'backups.list': {
    params: Record<string, never>;
    result: BackupsListResult;
  };
  'backups.create': {
    params: Record<string, never>;
    result: { created: boolean; backup?: BackupEntry; message?: string };
  };
  'backups.saveConfig': {
    params: BackupsSaveConfigParams;
    result: BackupsListResult;
  };
  'backups.delete': {
    params: { backupName: string };
    result: BackupsDeleteResult;
  };
  'backups.runScheduled': {
    params: Record<string, never>;
    result: BackupsRunScheduledResult;
  };
  'backups.restoreFromFile': {
    params: BackupsRestoreFromFileParams;
    result: BackupsRestoreResult;
  };
  'io.formats': {
    params: Record<string, never>;
    result: { importFormats: IoFormatEntry[]; exportFormats: IoFormatEntry[] };
  };
  'io.exportPlan': {
    params: { format: string; scope: 'page' | 'vault'; pageId?: string };
    result: { fileCount: number; previewPath: string; summary: string };
  };
  'projects.list': {
    params: Record<string, never>;
    result: { projects: CodeProjectSummary[] };
  };
  'flashcards.due': {
    params: Record<string, never>;
    result: FlashcardsDueResult;
  };
  'flashcards.review': {
    params: { cardId: string; rating: 1 | 2 | 3 | 4 };
    result: { cardId: string; nextIntervalDays: number; remaining: number };
  };
  'habits.summary': {
    params: Record<string, never>;
    result: { today: string; habits: HabitEntry[] };
  };
  'habits.toggle': {
    params: { habitId: string; date?: string };
    result: { habit: HabitEntry };
  };
  'canvas.read': {
    params: { canvasId: string };
    result: CanvasDocument;
  };
  'canvas.save': {
    params: { canvas: CanvasDocument };
    result: CanvasDocument;
  };
  'conflicts.list': {
    params: Record<string, never>;
    result: { conflicts: ConflictEntry[] };
  };
  'conflicts.resolve': {
    params: {
      conflictId: string;
      choice: ConflictResolutionChoice;
      mergedContent?: string;
    };
    result: { resolved: boolean; remaining: number };
  };
  'replace.preview': {
    params: { find: string; replace: string; caseSensitive?: boolean; regex?: boolean };
    result: { totalMatches: number; files: ReplaceFileMatch[] };
  };
  'replace.apply': {
    params: {
      find: string;
      replace: string;
      caseSensitive?: boolean;
      regex?: boolean;
      pageIds?: string[];
    };
    result: { replacedCount: number; modifiedPages: number };
  };
  'attachments.list': {
    params: { kind?: AttachmentFilterKind; query?: string };
    result: { items: AttachmentItem[]; totalBytes: number };
  };
  'lock.status': {
    params: Record<string, never>;
    result: LockStatus;
  };
  'lock.unlock': {
    params: { passphrase: string; biometricVerified?: boolean };
    result: LockUnlockResult;
  };
  'lock.lock': {
    params: Record<string, never>;
    result: { locked: boolean };
  };
  'lock.configure': {
    params: LockConfigureParams;
    result: LockStatus;
  };
  'lock.activity': {
    params: { event: LockActivityEvent };
    result: LockStatus;
  };
  'encryption.status': {
    params: { pageId: string };
    result: EncryptionStatusResult;
  };
  'encryption.unlockNote': {
    params: { pageId: string; password: string };
    result: EncryptionUnlockNoteResult;
  };
  'encryption.lockNote': {
    params: { pageId?: string };
    result: EncryptionLockNoteResult;
  };
  'encryption.encryptNote': {
    params: { pageId: string; password: string; hint?: string };
    result: EncryptionNoteTransformResult;
  };
  'encryption.decryptNotePermanently': {
    params: { pageId: string; password: string };
    result: EncryptionNoteTransformResult;
  };
  'encryption.encryptInline': {
    params: {
      pageId: string;
      text: string;
      password: string;
      hint?: string;
      hidden?: boolean;
      start?: number;
      end?: number;
    };
    result: EncryptionEncryptInlineResult;
  };
  'encryption.decryptInline': {
    params: {
      pageId: string;
      spanIndex: number;
      password?: string;
      permanent?: boolean;
    };
    result: EncryptionDecryptInlineResult;
  };
  'notifications.list': {
    params: Record<string, never>;
    result: { unreadCount: number; items: NotificationItem[] };
  };
  'notifications.markAllRead': {
    params: Record<string, never>;
    result: { unreadCount: number };
  };
  'trash.list': {
    params: Record<string, never>;
    result: TrashListResult;
  };
  'trash.restore': {
    params: { trashPath: string };
    result: TrashRestoreResult;
  };
  'trash.deletePermanent': {
    params: { trashPath: string };
    result: TrashDeleteResult;
  };
  'trash.empty': {
    params: Record<string, never>;
    result: TrashEmptyResult;
  };
  'history.list': {
    params: { pageId: string };
    result: HistoryListResult;
  };
  'history.read': {
    params: { pageId: string; snapshotId: string };
    result: HistoryReadResult;
  };
  'history.restore': {
    params: { pageId: string; snapshotId: string };
    result: PageDetail;
  };
  'cleanup.scan': {
    params: Record<string, never>;
    result: CleanupScanResult;
  };
  'cleanup.trash': {
    params: { paths: string[] };
    result: CleanupTrashResult;
  };
  'periodic.list': {
    params: { period?: PeriodicKind };
    result: PeriodicListResult;
  };
  'periodic.open': {
    params: { period: PeriodicKind; date?: string };
    result: PeriodicOpenResult;
  };
  'templates.list': {
    params: Record<string, never>;
    result: TemplatesListResult;
  };
  'templates.createPage': {
    params: { templatePath: string; title: string; folder?: string };
    result: TemplateCreatePageResult;
  };
  'templates.saveFromPage': {
    params: { pageId: string; templateName: string };
    result: TemplateSaveFromPageResult;
  };
  'stats.summary': {
    params: { pageId?: string };
    result: StatsSummaryResult;
  };
  'page.qr': {
    params: { pageId: string; blockIndex?: number; format?: 'plain' | 'markdown' };
    result: PageQrResult;
  };
  'dates.parse': {
    params: DatesParseParams;
    result: DatesParseResult;
  };
  'vim.feed': {
    params: VimFeedParams;
    result: VimFeedResult;
  };
  'vim.reset': {
    params: VimResetParams;
    result: VimResetResult;
  };
  'comments.list': {
    params: { pageId: string };
    result: CommentListResult;
  };
  'comments.add': {
    params: CommentsAddParams;
    result: CommentListResult;
  };
  'comments.resolve': {
    params: CommentsResolveParams;
    result: CommentListResult;
  };
  'comments.delete': {
    params: CommentsDeleteParams;
    result: CommentListResult;
  };
  'themes.list': {
    params: Record<string, never>;
    result: ThemesListResult;
  };
  'themes.apply': {
    params: ThemesApplyParams;
    result: ThemesApplyResult;
  };
  'drawing.list': {
    params: Record<string, never>;
    result: DrawingListResult;
  };
  'drawing.read': {
    params: { path: string };
    result: DrawingSceneDto;
  };
  'drawing.save': {
    params: DrawingSaveParams;
    result: DrawingSaveResult;
  };
  'drawing.importExcalidraw': {
    params: DrawingImportExcalidrawParams;
    result: DrawingImportExcalidrawResult;
  };
  'canvas.list': {
    params: Record<string, never>;
    result: CanvasListResult;
  };
  'bases.list': {
    params: Record<string, never>;
    result: BasesListResult;
  };
  'bases.evaluate': {
    params: BasesEvaluateParams;
    result: BasesEvaluateResult;
  };
  'bases.save': {
    params: BasesSaveParams;
    result: BasesSaveResult;
  };
  'properties.list': {
    params: Record<string, never>;
    result: PropertiesListResult;
  };
  'properties.manage': {
    params: PropertiesManageParams;
    result: PropertiesManageResult;
  };
  'bookmarks.list': {
    params: Record<string, never>;
    result: BookmarksListResult;
  };
  'bookmarks.save': {
    params: { items: BookmarkItemDto[] };
    result: BookmarksListResult;
  };
  'page.merge': {
    params: { sourcePageId: string; targetPageId: string; deleteSource?: boolean };
    result: PageMergeResult;
  };
  'page.extract': {
    params: {
      sourcePageId: string;
      title: string;
      selection: string;
      embed?: boolean;
      folderId?: string;
    };
    result: PageExtractResult;
  };
  'page.createUnique': {
    params: { titleSuffix?: string; folder?: string; templatePath?: string };
    result: PageDetail;
  };
  'page.random': {
    params: { excludePageId?: string; folderId?: string; tag?: string };
    result: PageRandomResult;
  };
  'page.linkMention': {
    params: { sourcePageId: string; targetPageId: string; snippet?: string };
    result: PageLinkMentionResult;
  };
  'page.saveAttachment': {
    params: { filename: string; base64Data: string; pageId?: string };
    result: PageSaveAttachmentResult;
  };
  'templates.insert': {
    params: { templatePath: string; pageId?: string; title?: string };
    result: TemplatesInsertResult;
  };
  'snippets.list': {
    params: Record<string, never>;
    result: SnippetsListResult;
  };
  'snippets.save': {
    params: { name: string; css: string; enabled?: boolean };
    result: SnippetsListResult;
  };
  'snippets.toggle': {
    params: { name: string; enabled: boolean };
    result: SnippetsListResult;
  };
  'snippets.delete': {
    params: { name: string };
    result: SnippetsListResult;
  };
  'hotkeys.list': {
    params: Record<string, never>;
    result: HotkeysListResult;
  };
  'hotkeys.set': {
    params: { commandId: string; keys?: string };
    result: HotkeysListResult;
  };
  'workspaces.list': {
    params: Record<string, never>;
    result: WorkspacesListResult;
  };
  'workspaces.save': {
    params: { name: string; stateJson?: string; delete?: boolean };
    result: WorkspacesListResult;
  };
  'graph.saveConfig': {
    params: { config: GraphConfigDto };
    result: GraphConfigDto;
  };
  'format.convert': {
    params: FormatConvertParams;
    result: FormatConvertResult;
  };
  'tabs.pin': {
    params: { tabId: string; pinned: boolean };
    result: TabsState;
  };
  'backups.restore': {
    params: { backupName: string; dryRun?: boolean };
    result: BackupsRestoreResult;
  };
  'tasks.update': {
    params: TasksUpdateParams;
    result: { task: TaskItem; counts: TaskCounts };
  };
  'tasks.timeSummary': {
    params: TasksTimeSummaryParams;
    result: TasksTimeSummaryResult;
  };
  'tasks.savedQueries': {
    params: Record<string, never>;
    result: { queries: SavedTaskQuery[] };
  };
  'tasks.saveQuery': {
    params: TasksSaveQueryParams;
    result: { queries: SavedTaskQuery[] };
  };
  'tasks.deleteQuery': {
    params: { id: string };
    result: { deleted: boolean; queries: SavedTaskQuery[] };
  };
  'habits.create': {
    params: HabitsCreateParams;
    result: { habit: HabitEntry };
  };
  'habits.update': {
    params: HabitsUpdateParams;
    result: { habit: HabitEntry };
  };
  'habits.delete': {
    params: { habitId: string };
    result: { deleted: boolean; habitId: string };
  };
  'habits.log': {
    params: HabitsLogParams;
    result: { habit: HabitEntry };
  };
  'flashcards.stats': {
    params: Record<string, never>;
    result: FlashcardsStatsResult;
  };
  'flashcards.getSettings': {
    params: Record<string, never>;
    result: FlashcardsSettingsDto;
  };
  'flashcards.saveSettings': {
    params: FlashcardsSaveSettingsParams;
    result: FlashcardsSettingsDto;
  };
  'flashcards.fitFsrs': {
    params: FlashcardsFitParams;
    result: FlashcardsFitResult;
  };
  'gym.summary': {
    params: GymSummaryParams;
    result: GymSummaryResult;
  };
  'gym.logSet': {
    params: GymLogSetParams;
    result: GymMutationResult;
  };
  'gym.startPlan': {
    params: GymStartPlanParams;
    result: GymMutationResult;
  };
  'gym.toggleExercise': {
    params: GymToggleExerciseParams;
    result: GymMutationResult;
  };
  'gym.logWeight': {
    params: GymLogWeightParams;
    result: GymMutationResult;
  };
  'qr.encode': {
    params: QrEncodeParams;
    result: PageQrResult;
  };
  'qr.receive': {
    params: QrReceiveParams;
    result: QrReceiveResult;
  };
  'io.analyzeCsv': {
    params: IoAnalyzeCsvParams;
    result: IoCsvAnalysisResult;
  };
  'io.importFiles': {
    params: IoImportFilesParams;
    result: IoImportFilesResult;
  };
  'io.exportPage': {
    params: IoExportPageParams;
    result: IoExportPageResult;
  };
  'spell.check': {
    params: SpellCheckParams;
    result: SpellCheckResult;
  };
  'spell.addWord': {
    params: SpellWordParams;
    result: SpellConfigResult;
  };
  'spell.ignoreWord': {
    params: SpellWordParams;
    result: SpellConfigResult;
  };
  'spell.getConfig': {
    params: Record<string, never>;
    result: SpellConfigResult;
  };
  'spell.setConfig': {
    params: SpellSetConfigParams;
    result: SpellConfigResult;
  };
  'writing.presets': {
    params: Record<string, never>;
    result: WritingPresetsResult;
  };
  'writing.diff': {
    params: WritingDiffParams;
    result: WritingDiffResult;
  };
  'editor.blockRefs': {
    params: EditorBlocksParams;
    result: EditorBlocksResult;
  };
  'editor.headings': {
    params: EditorHeadingsParams;
    result: EditorHeadingsResult;
  };
  'editor.inputRule': {
    params: EditorInputRuleParams;
    result: EditorInputRuleResult;
  };
  'table.mutate': {
    params: TableMutateParams;
    result: TableMutateResult;
  };
  'table.exportCsv': {
    params: TableExportCsvParams;
    result: TableExportCsvResult;
  };
  'journal.dayContext': {
    params: JournalDayContextParams;
    result: JournalDayContextResult;
  };
  'pages.listMeta': {
    params: PagesListMetaParams;
    result: PagesListMetaResult;
  };
  'pages.bulkAction': {
    params: PagesBulkActionParams;
    result: PagesBulkActionResult;
  };
  'tags.rename': {
    params: TagsRenameParams;
    result: TagsRenameResult;
  };
  'tags.blocks': {
    params: TagsBlocksParams;
    result: TagsBlocksResult;
  };
  'search.savedList': {
    params: Record<string, never>;
    result: SearchSavedListResult;
  };
  'search.save': {
    params: SearchSaveParams;
    result: SearchSavedListResult;
  };
  'search.delete': {
    params: SearchDeleteParams;
    result: SearchSavedListResult;
  };
  'vault.getConfig': {
    params: Record<string, never>;
    result: VaultConfigDto;
  };
  'vault.setConfig': {
    params: VaultConfigPatch;
    result: VaultConfigDto;
  };
  'layout.get': {
    params: Record<string, never>;
    result: UiLayoutSnapshot;
  };
  'layout.set': {
    params: UiLayoutPatch;
    result: UiLayoutSnapshot;
  };
  'layout.reset': {
    params: Record<string, never>;
    result: UiLayoutSnapshot;
  };
  'extensions.getSource': {
    params: { id: string };
    result: ExtensionSourceResult;
  };
  'extensions.saveSource': {
    params: { id: string; source: string };
    result: ExtensionSourceResult;
  };
  'extensions.restoreBuiltIn': {
    params: { id: string };
    result: ExtensionSourceResult;
  };
  'hotkeys.resetAll': {
    params: Record<string, never>;
    result: HotkeysListResult;
  };
  'media.modelsStatus': {
    params: Record<string, never>;
    result: MediaModelsStatusResult;
  };
  'media.modelAction': {
    params: MediaModelActionParams;
    result: MediaModelsStatusResult;
  };
  'widgets.snapshot': {
    params: WidgetsSnapshotParams;
    result: WidgetsSnapshotResult;
  };
  'widgets.applyInbox': {
    params: WidgetsApplyInboxParams;
    result: WidgetsApplyInboxResult;
  };
  'macros.list': {
    params: Record<string, never>;
    result: MacrosListResult;
  };
  'macros.save': {
    params: MacrosSaveParams;
    result: MacrosSaveResult;
  };
  'macros.delete': {
    params: MacrosDeleteParams;
    result: MacrosDeleteResult;
  };
  'macros.expand': {
    params: MacrosExpandParams;
    result: MacrosExpandResult;
  };
  'extensions.approvalReview': {
    params: ExtensionApprovalReviewParams;
    result: ExtensionApprovalReviewResult;
  };
  'extensions.approveVersion': {
    params: ExtensionApproveVersionParams;
    result: ExtensionApproveVersionResult;
  };
  'extensions.getSettings': {
    params: ExtensionSettingsParams;
    result: ExtensionSettingsResult;
  };
  'extensions.setSetting': {
    params: ExtensionSetSettingParams;
    result: ExtensionSettingsResult;
  };
  'extensions.resetSettings': {
    params: ExtensionSettingsParams;
    result: ExtensionSettingsResult;
  };
  'extensions.contributions': {
    params: ExtensionContributionsParams;
    result: ExtensionContributionsResult;
  };
  'extensions.activateContribution': {
    params: ExtensionActivateContributionParams;
    result: ExtensionActivateContributionResult;
  };
  'extensions.answerQuestion': {
    params: ExtensionAnswerQuestionParams;
    result: ExtensionAnswerQuestionResult;
  };
  'extensions.sandboxRenderView': {
    params: ExtensionSandboxRenderViewParams;
    result: ExtensionSandboxRenderViewResult;
  };
  'extensions.sandboxEvalConsole': {
    params: ExtensionSandboxEvalConsoleParams;
    result: ExtensionSandboxEvalConsoleResult;
  };
}

export interface SpellMarkDto {
  from: number;
  to: number;
  word: string;
  suggestions: string[];
}

export interface SpellCheckParams {
  text: string;
  languages?: string[];
}

export interface SpellCheckResult {
  enabled: boolean;
  languages: string[];
  marks: SpellMarkDto[];
  dictionaryWords: string[];
}

export interface SpellWordParams {
  word: string;
}

export interface SpellDictionaryStatusDto {
  language: string;
  available: boolean;
  dictionaryName?: string;
}

export interface SpellConfigResult {
  enabled: boolean;
  languages: string[];
  dictionaryWords: string[];
  available: boolean;
  dictionaries: SpellDictionaryStatusDto[];
}

export interface SpellSetConfigParams {
  enabled?: boolean;
  languages?: string[];
  dictionaryWords?: string[];
}

export interface WritingPresetDto {
  id: string;
  instruction: string;
}

export interface WritingPresetsResult {
  presets: WritingPresetDto[];
  maxText: number;
  maxContext: number;
}

export interface WritingDiffChangeDto {
  kind: 'same' | 'removed' | 'added';
  text: string;
}

export interface WritingDiffParams {
  before: string;
  after: string;
}

export interface WritingDiffResult {
  changes: WritingDiffChangeDto[];
}

export interface EditorBlocksParams {
  query?: string;
  pageId?: string;
  limit?: number;
}

export interface EditorBlockRefDto {
  pageId: string;
  pageTitle: string;
  blockId: string;
  explicitId?: string;
  text: string;
  line: number;
}

export interface EditorBlocksResult {
  items: EditorBlockRefDto[];
}

export interface EditorHeadingsParams {
  pageTitle?: string;
  query?: string;
}

export interface EditorHeadingRefDto {
  pageId: string;
  pageTitle: string;
  heading: string;
  level: number;
  alias?: string;
}

export interface EditorHeadingsResult {
  items: EditorHeadingRefDto[];
}

export interface EditorInputRuleParams {
  text: string;
  cursor: number;
  typed?: number;
  sourceMode?: boolean;
}

export interface EditorInputRuleResult {
  matched: boolean;
  from: number;
  to: number;
  replace: string;
}

export type TableOp =
  | { type: 'setCell'; row: number; col: number; value: string }
  | { type: 'addRow'; at?: number }
  | { type: 'deleteRow'; row: number }
  | { type: 'moveRow'; from: number; to: number }
  | { type: 'addColumn'; at?: number; header?: string }
  | { type: 'deleteColumn'; col: number }
  | { type: 'moveColumn'; from: number; to: number }
  | { type: 'setAlignment'; col: number; align: 'left' | 'center' | 'right' }
  | { type: 'sortByColumn'; col: number; ascending: boolean };

export interface TableMutateParams {
  pageId: string;
  tableIndex: number;
  op: TableOp;
}

export interface TableMutateResult {
  page: PageDetail;
  richBlocks: PageRichBlocksResult;
}

export interface TableExportCsvParams {
  pageId: string;
  tableIndex: number;
  separator?: string;
}

export interface TableExportCsvResult {
  csv: string;
  rows: number;
  cols: number;
}

export interface JournalDayContextParams {
  date?: string;
}

export interface JournalYearAgoItem {
  pageId: string;
  title: string;
  date: string;
  yearsAgo: number;
  excerpt: string;
  blockCount: number;
}

export interface JournalDayPlanItem {
  id: string;
  time: string;
  title: string;
  kind: 'event' | 'reminder' | 'task' | string;
  pageId: string;
  pageTitle: string;
  done: boolean;
  alarm: boolean;
}

export interface JournalDayTaskItem {
  id: string;
  text: string;
  done: boolean;
  overdue: boolean;
  priority?: string;
  due?: string;
  reminder?: string;
  pageId: string;
  pageTitle: string;
}

export interface JournalMissedReminderItem {
  id: string;
  text: string;
  when: string;
  alarm: boolean;
  pageId: string;
  pageTitle: string;
}

export interface JournalDayContextResult {
  date: string;
  yearAgo: JournalYearAgoItem[];
  dayPlan: JournalDayPlanItem[];
  dayTasks: JournalDayTaskItem[];
  missedReminders: JournalMissedReminderItem[];
}

export interface PagesListMetaParams {
  query?: string;
}

export interface PageMetaEntry {
  id: string;
  title: string;
  folderId: string;
  folderName: string;
  updatedAt: string;
  updatedMs: number;
  wordCount: number;
  backlinkCount: number;
  outgoingLinkCount: number;
  isOrphan: boolean;
  encrypted: boolean;
  favorite: boolean;
  tags: string[];
  openTasks: number;
}

export interface PagesListMetaResult {
  pages: PageMetaEntry[];
}

export type PagesBulkActionKind = 'addTag' | 'favorite' | 'unfavorite' | 'delete';

export interface PagesBulkActionParams {
  action: PagesBulkActionKind;
  pageIds: string[];
  tag?: string;
}

export interface PagesBulkActionResult {
  affected: number;
  message: string;
}

export interface TagsRenameParams {
  oldTag: string;
  newTag: string;
}

export interface TagsRenameResult {
  updatedPages: number;
  replacements: number;
  tags: TagEntry[];
}

export interface TagsBlocksParams {
  tag: string;
  limit?: number;
}

export interface TagBlockPreviewDto {
  pageId: string;
  pageTitle: string;
  blockId: string;
  line: number;
  text: string;
  tags: string[];
}

export interface TagsBlocksResult {
  items: TagBlockPreviewDto[];
}

export interface SavedSearchDto {
  id: string;
  name: string;
  query: string;
  semantic: boolean;
  createdAt: string;
}

export interface SearchSavedListResult {
  items: SavedSearchDto[];
}

export interface SearchSaveParams {
  name: string;
  query: string;
  semantic?: boolean;
}

export interface SearchDeleteParams {
  id: string;
}

export interface VaultConfigDto {
  journalsFolder: string;
  journalFileFormat: string;
  journalTemplate: string;
  weeklyFolder: string;
  weeklyFileFormat: string;
  weeklyTemplate: string;
  monthlyFolder: string;
  monthlyFileFormat: string;
  monthlyTemplate: string;
  templatesFolder: string;
  attachmentsFolder: string;
  newPagesFolder: string;
  defaultReminderTime: string;
  weekStartsOn: number;
  journalMode: NoteMode;
  pageMode: NoteMode;
  saveObsidianSettings: boolean;
  followsOutsideLinks: boolean;
  skippedOutsideLinks: boolean;
  adoptedFromObsidian: string[];
  warnings: string[];
  journalPreview: string;
  weeklyPreview: string;
  monthlyPreview: string;
}

export interface VaultConfigPatch {
  journalsFolder?: string;
  journalFileFormat?: string;
  journalTemplate?: string;
  weeklyFolder?: string;
  weeklyFileFormat?: string;
  weeklyTemplate?: string;
  monthlyFolder?: string;
  monthlyFileFormat?: string;
  monthlyTemplate?: string;
  templatesFolder?: string;
  attachmentsFolder?: string;
  newPagesFolder?: string;
  defaultReminderTime?: string;
  weekStartsOn?: number;
  journalMode?: NoteMode;
  pageMode?: NoteMode;
  saveObsidianSettings?: boolean;
  followsOutsideLinks?: boolean;
}

export interface LayoutItemDto {
  id: string;
  visible: boolean;
  separatorAfter?: boolean;
}

export interface UiLayoutSnapshot {
  sidebarHidden: boolean;
  sidebarSections: LayoutItemDto[];
  railItems: LayoutItemDto[];
  railExpands: boolean;
  bottomNavTabs: string[];
  moreHidden: string[];
  tabBar: boolean;
  layoutFollowsNotebook: boolean;
  dslText: string;
  warnings: string[];
  availableMoreIds: string[];
  maxBottomTabs: number;
}

export interface UiLayoutPatch {
  sidebarHidden?: boolean;
  sidebarSections?: LayoutItemDto[];
  railItems?: LayoutItemDto[];
  railExpands?: boolean;
  bottomNavTabs?: string[];
  moreHidden?: string[];
  tabBar?: boolean;
  layoutFollowsNotebook?: boolean;
  dslText?: string;
}

export interface ExtensionSourceResult {
  id: string;
  name: string;
  builtIn: boolean;
  customized: boolean;
  source: string;
  defaultSource: string;
  filePath?: string;
}

export interface MediaModelInfoDto {
  id: string;
  kind: string;
  name: string;
  sizeMb: number;
  installed: boolean;
  active: boolean;
  languages: string;
}

export interface MediaModelsStatusResult {
  semanticModels: MediaModelInfoDto[];
  whisperModels: MediaModelInfoDto[];
  ocrIndexedCount: number;
  semanticIndexedCount: number;
  totalNotes: number;
  message: string;
}

export interface MediaModelActionParams {
  kind: 'semantic' | 'whisper' | 'ocr';
  modelId?: string;
  action: 'download' | 'delete' | 'reindex';
}

export interface WidgetsSnapshotParams {
  locked?: boolean;
  weekStartsOn?: number;
  remindersOn?: boolean;
}

export interface WidgetsSnapshotResult {
  snapshotJson: string;
  version: number;
  built: string;
  locked: boolean;
  taskCount: number;
  dayCount: number;
  noteCount: number;
}

export interface WidgetsApplyInboxParams {
  actionsJson?: string;
  doneKeys?: string[];
}

export interface WidgetsApplyInboxResult {
  added: number;
  doneToggled: number;
  failed: number;
  message: string;
  errors: string[];
}

export type RpcMethodName = keyof RpcMethods;
export type RpcParams<M extends RpcMethodName> = RpcMethods[M]['params'];
export type RpcResult<M extends RpcMethodName> = RpcMethods[M]['result'];

export type ShellEvent =
  | {
      type: 'vault.changed';
      vaultPath: string;
      reason: 'opened' | 'created' | 'closed' | 'deleted' | 'pages' | 'tasks' | 'journal';
    }
  | {
      type: 'theme.changed';
      cssVars: Record<string, string>;
      dark: boolean;
      newLook: boolean;
      accent: AccentName;
      outlineStyle: OutlineStyle;
      reduceMotion: boolean;
      themeMode?: ThemeMode;
      customAccent?: string;
      lightSurface?: string;
      darkSurface?: string;
      interfaceScale?: number;
      density?: UiDensity;
      uiFont?: string;
      readingFont?: string;
      monoFont?: string;
    }
  | {
      type: 'settings.changed';
      settings: AppSettingsSnapshot;
    }
  | {
      type: 'sync.status';
      status: SyncStatus;
    }
  | {
      type: 'reminder.upcoming';
      reminder: UpcomingReminder;
    }
  | {
      type: 'agent.status';
      threadId: string;
      state: AgentThreadState;
      waitingCount: number;
      runningCount: number;
    }
  | {
      type: 'navigate';
      target: NavigateTarget;
    }
  | {
      type: 'toast';
      id: string;
      message: string;
      tone?: 'neutral' | 'success' | 'warning' | 'danger';
      actionLabel?: string;
      actionCommandId?: string;
    };

export type ShellEventType = ShellEvent['type'];

// ---- Milestone 9B: User Macros & Plugin/Extension UX (Desktop, Android & WASM) ------------------

export interface UserMacroEntry {
  id: string;
  name: string;
  trigger: string;
  body: string;
  description: string;
  builtIn: boolean;
  updatedAtMs: number;
}

export interface MacrosListResult {
  macros: UserMacroEntry[];
}

export interface MacrosSaveParams {
  id?: string;
  name: string;
  trigger?: string;
  body: string;
  description?: string;
}

export interface MacrosSaveResult {
  macro: UserMacroEntry;
  macros: UserMacroEntry[];
}

export interface MacrosDeleteParams {
  id: string;
}

export interface MacrosDeleteResult {
  deleted: boolean;
  id: string;
  macros: UserMacroEntry[];
}

export interface MacrosExpandParams {
  source: string;
  pagePath?: string;
  pageTitle?: string;
  selection?: string;
}

export interface MacrosExpandResult {
  ok: boolean;
  expanded: string;
  state: 'ok' | 'approval' | 'off' | 'error' | 'unknown';
  extensionId?: string;
  extensionTitle?: string;
  extensionPath?: string;
  builtIn: boolean;
  message?: string;
}

export interface ExtensionDiffLineDto {
  kind: 'context' | 'add' | 'remove';
  oldLine?: number;
  newLine?: number;
  text: string;
}

export interface ExtensionApprovalReviewParams {
  id: string;
  path?: string;
}

export interface ExtensionApprovalReviewResult {
  id: string;
  path: string;
  title: string;
  hash: string;
  before: boolean;
  builtin: string;
  added: number;
  removed: number;
  permissions: string[];
  newPermissions: string[];
  diffLines: ExtensionDiffLineDto[];
  approved: boolean;
}

export interface ExtensionApproveVersionParams {
  id: string;
  path?: string;
  expectedHash: string;
}

export interface ExtensionApproveVersionResult {
  outcome: 'ok' | 'changed' | 'not_found';
  hash: string;
  state: string;
  message: string;
}

export interface ExtensionSettingChoiceDto {
  value: string;
  label: string;
}

export interface ExtensionSettingRowDto {
  key: string;
  kind: 'heading' | 'toggle' | 'number' | 'text' | 'choice' | 'button';
  label: string;
  description: string;
  placeholder: string;
  unit: string;
  value: unknown;
  defaultValue: unknown;
  min?: number;
  max?: number;
  step?: number;
  choices: ExtensionSettingChoiceDto[];
}

export interface ExtensionSettingsParams {
  extensionId: string;
}

export interface ExtensionSetSettingParams {
  extensionId: string;
  key: string;
  value: unknown;
}

export interface ExtensionSettingsResult {
  extensionId: string;
  title: string;
  rows: ExtensionSettingRowDto[];
}

export interface ExtensionContributionDto {
  extension: string;
  extensionTitle: string;
  id: string;
  slot: 'sidebar' | 'pageMenu' | 'blockMenu' | 'editor' | 'mobileBar';
  label: string;
  icon: string;
  title: string;
}

export interface ExtensionContributionsParams {
  slot?: string;
}

export interface ExtensionContributionsResult {
  revision: number;
  items: ExtensionContributionDto[];
}

export interface ExtensionQuestionFieldDto {
  key: string;
  kind: 'text' | 'number';
  label: string;
  placeholder: string;
  unit: string;
  textValue: string;
  numberValue: number;
  step: number;
  min?: number;
  max?: number;
}

export interface ExtensionQuestionDto {
  serial: number;
  extensionId: string;
  extensionTitle: string;
  kind: 'ask' | 'choose' | 'form';
  title: string;
  details: string;
  placeholder: string;
  options: string[];
  fields: ExtensionQuestionFieldDto[];
}

export interface ExtensionActivateContributionParams {
  extension: string;
  id: string;
  slot: string;
  pagePath?: string;
  line?: number;
}

export interface ExtensionActivateContributionResult {
  ok: boolean;
  message: string;
  openDestination?: string;
  openPageId?: string;
  insertText?: string;
  question?: ExtensionQuestionDto;
}

export interface ExtensionAnswerQuestionParams {
  serial: number;
  cancelled?: boolean;
  text?: string;
  choice?: string;
  formValues?: Record<string, unknown>;
}

export interface ExtensionAnswerQuestionResult {
  ok: boolean;
  message: string;
  nextQuestion?: ExtensionQuestionDto;
}

export interface ExtensionSandboxRenderViewParams {
  extensionId: string;
  viewId?: string;
  action?: string;
  payload?: unknown;
}

export interface ExtensionSandboxRenderViewResult {
  ok: boolean;
  extensionId: string;
  viewId: string;
  title: string;
  runtime: string;
  root: unknown;
  logs: string[];
  durationMs: number;
  message?: string;
  error?: string;
  question?: ExtensionQuestionDto;
}

export interface ExtensionSandboxEvalConsoleParams {
  code: string;
  extensionId?: string;
}

export interface ExtensionSandboxEvalConsoleResult {
  ok: boolean;
  output: string;
  logs: string[];
  durationMs: number;
  mutatedPaths: string[];
  error?: string;
}
