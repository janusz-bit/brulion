import {
  addPluginListener,
  convertFileSrc,
  invoke as tauriInvoke,
  type PluginListener,
} from '@tauri-apps/api/core';
import { emit, emitTo, listen, type UnlistenFn } from '@tauri-apps/api/event';
import type {
  AgentDrawingPreview,
  AgentProposedChange,
  AgentQuestionCard,
  AppSettingsSnapshot,
  CalendarItem,
  CsvImportOptionsDto,
  ExtensionQuestionDto,
  ExtensionQuestionFieldDto,
  IoCsvAnalysisResult,
  PlatformKind,
  ReminderSoundConfig,
  ReminderSoundMode,
  ShellEvent,
  ToastTone,
  WidgetDoneItem,
} from './protocol';
import { loadBrowserParity } from './browserClient';
import { isTauriRuntime, TAURI_EVENT_CHANNEL } from './transports/tauri';
import { getGlobalWasmBridge, isWasmRuntime } from './transports/wasm';
import { bytesToBase64 } from './wasmVaultAssets';
import {
  getWebNotificationPermission,
  requestWebNotificationPermission,
} from './pwaRuntime';

export const CLOSE_TO_TRAY_STORAGE_KEY = 'brulion.closeToTray';
export const QUIT_REQUESTED_EVENT = 'brulion://quit-requested';
/** A window was told to stay, and tells all of them: the quit they were asked about is off. */
export const QUIT_CALLED_OFF_EVENT = 'brulion://quit-called-off';
export const NOTEBOOK_LEAVING_EVENT = 'brulion://notebook-leaving';
export const ANDROID_PLUGIN_NAME = 'brulion-android';

let androidPageRetired = false;

/**
 * This page's window is gone and another page has the new one: Back, the bars, the widgets and
 * whatever else the plugin does are not its to set any more. The plugin cannot tell the two pages
 * apart, their commands look the same.
 */
export function retireAndroidPage(): void {
  androidPageRetired = true;
}

const invoke = ((...call: Parameters<typeof tauriInvoke>) =>
  androidPageRetired && call[0].startsWith(`plugin:${ANDROID_PLUGIN_NAME}|`)
    ? new Promise(() => {}) // Its answers go to the new page in any case.
    : tauriInvoke(...call)) as typeof tauriInvoke;
export const ANDROID_ACTIVATION_EVENT = 'notification-activated';
export const ANDROID_SHARE_RECEIVED_EVENT = 'share-received';
export const ANDROID_AUTOMATION_URI_EVENT = 'automation-uri';
export const ANDROID_WIDGET_INBOX_EVENT = 'widget-inbox-updated';
export const ANDROID_AGENT_STOP_EVENT = 'agent-stop-requested';
export const ANDROID_SHARED_VAULT_PATH = '/storage/emulated/0/Brulion';

const SAFE_EXTERNAL_URL_PREFIXES = ['https://', 'http://', 'mailto:'] as const;
const PASSTHROUGH_ASSET_URL_PREFIXES = ['data:', 'blob:', 'http:', 'https:', 'asset:'] as const;

export interface PickVaultDirectoryOptions {
  defaultPath?: string;
  title?: string;
}

export interface PickImportFileOptions {
  defaultPath?: string;
  title?: string;
  extensions?: string[];
  filterName?: string;
}

export interface ImporterCapabilityDto {
  id: string;
  name: string;
  description: string;
  extensions: string[];
  acceptsDirectory: boolean;
  acceptsFile: boolean;
}

export interface ExporterCapabilityDto {
  id: string;
  name: string;
  description: string;
  defaultExtension: string;
  producesDirectory: boolean;
}

export interface IoCapabilitiesDto {
  importers: ImporterCapabilityDto[];
  exporters: ExporterCapabilityDto[];
}

export interface ImportRunRequest {
  importerId: string;
  sourcePath: string;
  targetFolder?: string;
  dryRun?: boolean;
  csvOptions?: CsvImportOptionsDto;
  files?: Array<{ name: string; content: string }>;
  content?: string;
}

export interface ImportRunResult {
  importerId: string;
  dryRun?: boolean;
  importedPages: number;
  importedAssets: number;
  skipped: number;
  samplePaths?: string[];
  warnings: string[];
  targetFolder: string;
}

export interface AnalyzeCsvFileRequest {
  sourcePath: string;
  flavor?: 'generic' | 'airtable';
  options?: CsvImportOptionsDto;
}

export interface ExportRunRequest {
  exporterId: string;
  destinationPath: string;
  pageIds?: string[];
  paperSize?: 'a4' | 'letter' | 'legal' | 'a5';
  marginMm?: number;
  includeToc?: boolean;
  pageNumbers?: boolean;
  password?: string;
  passwordHint?: string;
}

export interface ExportRunResult {
  exporterId: string;
  filesWritten: number;
  totalBytes: number;
  outputPath: string;
  warnings: string[];
}

export type PublishScopeKind = 'vault' | 'page' | 'tag';

export interface PublishRequest {
  scope: PublishScopeKind;
  pageId?: string;
  tag?: string;
  siteTitle: string;
  includeAttachments: boolean;
}

export interface PublishPreviewResult {
  pageCount: number;
  assetCount: number;
  totalBytes: number;
  excludedCount: number;
  samplePaths: string[];
}

export interface PublishFolderRequest {
  destinationDir: string;
  scope: PublishScopeKind;
  pageId?: string;
  tag?: string;
  siteTitle: string;
  includeAttachments: boolean;
  password?: string;
  passwordHint?: string;
}

export interface PublishFolderResult {
  filesWritten: number;
  totalBytes: number;
  protected: boolean;
  outputPath: string;
  indexPath: string;
  excludedCount: number;
}

export type AndroidPermissionKind =
  | 'allFiles'
  | 'notifications'
  | 'exactAlarms'
  | 'fullScreenIntent';

export interface AndroidPermissionsState {
  allFiles: boolean;
  notifications: boolean;
  exactAlarms: boolean;
  fullScreenIntent: boolean;
}

export interface AndroidReminderInput {
  id: number;
  title: string;
  body: string;
  at: number;
  alarm: boolean;
  path: string;
  line: number;
  ringMinutes?: number;
}

/**
 * The reminder settings the Android side applies itself (`AndroidReminderSettings` of the
 * `brulion-android` contract): a notification's "Snooze" button, the alarm screen and a reboot work
 * while the page is closed. A field left out keeps what the phone has.
 */
export interface AndroidReminderSettingsInput {
  /** Minutes "Snooze" sleeps (1–120), also on the button's label. */
  snoozeMinutes?: number;
  /** Whether reminders that came due while the phone was off are still shown. */
  notifyMissed?: boolean;
  /** Sound mode of reminders; Silent and Vibrate take the sound off the notification channel. */
  reminderSound?: ReminderSoundMode;
  /** Sound mode of alarms. */
  alarmSound?: ReminderSoundMode;
}

export interface AndroidScheduleResult {
  scheduled: number;
  exact: boolean;
}

export interface AndroidActivation {
  path?: string;
  line?: number;
}

export type SyncProviderKind = 'local' | 'nextcloud' | 'webdav' | 'folder';

export interface SyncConfigDto {
  provider: SyncProviderKind;
  serverUrl: string;
  remoteFolder: string;
  username: string;
  hasPassword: boolean;
  localFolder: string;
  e2eEnabled: boolean;
  hasE2ePassphrase: boolean;
  syncIntervalMinutes: number;
}

export interface SaveSyncConfigPayload {
  provider: SyncProviderKind;
  serverUrl: string;
  remoteFolder: string;
  username: string;
  password?: string | null;
  clearPassword?: boolean;
  localFolder: string;
  e2eEnabled?: boolean;
  e2ePassphrase?: string | null;
  clearE2ePassphrase?: boolean;
  syncIntervalMinutes?: number;
}

export interface SyncTestResult {
  ok: boolean;
  message: string;
  resolvedUrl?: string;
}

export interface SyncDeletionItemDto {
  path: string;
  direction: 'local' | 'remote';
}

export interface SyncProgressDto {
  running: boolean;
  phase: string;
  done: number;
  total: number;
  path: string;
  bytesDone: number;
  changes: number;
  errors: number;
  elapsedMs: number;
}

export interface SyncHistoryChangeDto {
  action: string;
  path: string;
}

export interface SyncHistoryErrorDto {
  path: string;
  message: string;
  code: string;
  status: number;
}

export interface SyncHistoryRunDto {
  runNumber: number;
  startedAt: string;
  finishedAt: string;
  durationMs: number;
  trigger: string;
  outcome: string;
  uploaded: number;
  downloaded: number;
  deletedLocal: number;
  deletedRemote: number;
  merged: number;
  conflicts: number;
  fileErrors: number;
  pendingDeletions: number;
  repeats: number;
  errorMessage: string;
  conflictPaths: string[];
  errors: SyncHistoryErrorDto[];
  changes: SyncHistoryChangeDto[];
}

export interface KeychainStatusDto {
  backend: string;
  available: boolean;
  storedKeys: number;
}

export const SYNC_PROGRESS_EVENT = 'brulion:sync-progress';
export const VIEW_WANTED_EVENT = 'brulion://view-wanted';
export const EXTENSION_TIMERS_EVENT = 'brulion://extension-timers';
export const EXTENSION_NOTIFY_EVENT = 'brulion://extension-notify';

export interface ExtRunningTimerDto {
  id: string;
  extensionId: string;
  timerId: string;
  extensionTitle: string;
  label: string;
  message: string;
  totalSeconds: number;
  remainingSeconds: number;
  startedAtMs: number;
  endAtMs: number;
  nativeArmed: boolean;
}

export interface ExtTimerEndedDto {
  id: string;
  extensionId: string;
  timerId: string;
  extensionTitle: string;
  label: string;
  message: string;
  seconds: number;
  endedAtMs: number;
  late: boolean;
}

export interface ExtTimersEventDto {
  timers: ExtRunningTimerDto[];
  ended?: ExtTimerEndedDto[];
}

export interface ExtNotificationEventDto {
  id: string;
  extensionId: string;
  extensionTitle: string;
  title: string;
  text: string;
  page?: string;
  pagePath?: string;
  timestampMs: number;
  deliveredOs: boolean;
}

export interface SyncRunResult {
  ok: boolean;
  state: 'synced' | 'conflict' | 'offline' | 'local';
  provider: string;
  lastSyncedAt: string;
  uploaded: number;
  downloaded: number;
  deleted: number;
  merged: number;
  conflicts: number;
  message: string;
  error?: string;
  encrypted?: boolean;
  recoveryKey?: string;
  needsConfirmation?: boolean;
  pendingDeletions?: SyncDeletionItemDto[];
  skipped?: number;
  skippedPaths?: string[];
}

export const DEFAULT_SYNC_CONFIG: SyncConfigDto = {
  provider: 'local',
  serverUrl: '',
  remoteFolder: 'Brulion',
  username: '',
  hasPassword: false,
  localFolder: '',
  e2eEnabled: false,
  hasE2ePassphrase: false,
  syncIntervalMinutes: 0,
};

export const DEFAULT_KEYCHAIN_STATUS: KeychainStatusDto = {
  backend: 'file-0600',
  available: false,
  storedKeys: 0,
};

export type AiProviderKind = 'none' | 'local' | 'anthropic' | 'openai';

export interface AiConfigDto {
  provider: AiProviderKind;
  baseUrl: string;
  model: string;
  hasApiKey: boolean;
  systemPrompt: string;
  effectiveModel: string;
  localModelId?: string;
  localProjectorPath?: string;
  localContextTokens?: number;
  localThreads?: number;
  localRuntimePath?: string;
}

export interface SaveAiConfigPayload {
  provider: AiProviderKind;
  baseUrl: string;
  model: string;
  apiKey?: string | null;
  clearApiKey?: boolean;
  systemPrompt: string;
  localModelId?: string;
  localProjectorPath?: string;
  localContextTokens?: number;
  localThreads?: number;
  localRuntimePath?: string;
}

export interface AiTestResult {
  ok: boolean;
  message: string;
  model?: string;
}

export interface AiChatMessageInput {
  role: 'user' | 'assistant';
  text: string;
}

export interface AiSendArgs {
  messages: AiChatMessageInput[];
  activePageId?: string;
  mode?: string;
  model?: string;
  /** The browser edition only: the system text of the request, in place of the configured one
   *  and the active note (the writing help has its own). */
  system?: string;
  /** The browser edition only: the answer's token budget (0 or none: the provider's default). */
  maxTokens?: number;
  /** The browser edition only: ends the request (a stopped or closed writing help). */
  signal?: AbortSignal;
  /** The browser edition only: how long the request may take, in ms (none: no limit). */
  timeoutMs?: number;
}

export interface AiSendResult {
  ok: boolean;
  text: string;
  model: string;
  inputTokens: number;
  outputTokens: number;
  error?: string;
  /** The browser edition only: why the provider stopped — `length` (cut off at its limit),
   *  `refused` (declined), `stop` (whole), `other`. */
  finishReason?: 'stop' | 'length' | 'refused' | 'other';
}

export const DEFAULT_AI_CONFIG: AiConfigDto = {
  provider: 'none',
  baseUrl: '',
  model: '',
  hasApiKey: false,
  systemPrompt: '',
  effectiveModel: '',
};

// Wave 11A: GitHub / GitLab / Forgejo, CalDAV & Syncthing DTOs
export type GitHostKind = 'github' | 'gitlab' | 'forgejo';
export type GitHubSyncMode = 'pull' | 'push' | 'sync';

export interface GitHubConfigDto {
  hostKind: GitHostKind;
  apiBaseUrl: string;
  owner: string;
  repo: string;
  branch: string;
  subdir: string;
  hasToken: boolean;
  autoPullOnOpen: boolean;
  commitAuthorName: string;
  commitAuthorEmail: string;
  lastSyncedAt: string;
  lastCommitSha: string;
}

export interface SaveGitHubConfigPayload {
  hostKind: GitHostKind;
  apiBaseUrl: string;
  owner: string;
  repo: string;
  branch: string;
  subdir: string;
  token?: string | null;
  clearToken?: boolean;
  autoPullOnOpen?: boolean;
  commitAuthorName?: string;
  commitAuthorEmail?: string;
}

export interface GitHubTestResult {
  ok: boolean;
  message: string;
  defaultBranch: string;
  headSha: string;
}

export interface GitHubSyncResult {
  ok: boolean;
  pulledFiles: number;
  pushedFiles: number;
  headSha: string;
  conflicts: string[];
  message: string;
  proposalUrl?: string;
}

export interface GitHubLocalChangeDto {
  path: string;
  kind: 'added' | 'modified' | 'deleted';
  proposed: boolean;
  diffPreview: string;
}

export interface GitHubLocalChangesDto {
  hasPulled: boolean;
  headCommit: string;
  changes: GitHubLocalChangeDto[];
}

export interface GitHubCommitPayload {
  message: string;
  paths?: string[];
  propose?: boolean;
  proposalTitle?: string;
  proposalBody?: string;
}

export interface GitHubClonePayload {
  config: SaveGitHubConfigPayload;
  targetDir: string;
}

export interface GitHubCloneResult {
  ok: boolean;
  vaultPath: string;
  pulledFiles: number;
  headSha: string;
  message: string;
}

export const DEFAULT_GITHUB_CONFIG: GitHubConfigDto = {
  hostKind: 'github',
  apiBaseUrl: '',
  owner: '',
  repo: '',
  branch: 'main',
  subdir: '',
  hasToken: false,
  autoPullOnOpen: false,
  commitAuthorName: '',
  commitAuthorEmail: '',
  lastSyncedAt: '',
  lastCommitSha: '',
};

export interface CalDavAccountDto {
  id: string;
  label: string;
  enabled: boolean;
  serverUrl: string;
  username: string;
  hasPassword: boolean;
  emailAddresses: string[];
  calendarUrl: string;
  calendarName: string;
  taskListUrl: string;
  syncTasksBidirectional: boolean;
  alarmsEnabled: boolean;
}

export interface SaveCalDavAccountPayload {
  id?: string;
  label: string;
  enabled?: boolean;
  serverUrl: string;
  username: string;
  password?: string | null;
  clearPassword?: boolean;
  emailAddresses?: string[];
  calendarUrl: string;
  calendarName?: string;
  taskListUrl: string;
  syncTasksBidirectional: boolean;
  alarmsEnabled?: boolean;
}

export interface CalDavConfigDto {
  enabled: boolean;
  serverUrl: string;
  username: string;
  hasPassword: boolean;
  emailAddresses: string[];
  calendarUrl: string;
  taskListUrl: string;
  icsFeedUrls: string[];
  syncTasksBidirectional: boolean;
  alarmsEnabled: boolean;
  extraAccounts: CalDavAccountDto[];
  lastSyncedAt: string;
}

export interface SaveCalDavConfigPayload {
  enabled: boolean;
  serverUrl: string;
  username: string;
  password?: string | null;
  clearPassword?: boolean;
  emailAddresses?: string[];
  calendarUrl: string;
  taskListUrl: string;
  icsFeedUrls: string[];
  syncTasksBidirectional: boolean;
  alarmsEnabled?: boolean;
  extraAccounts?: SaveCalDavAccountPayload[];
  accountId?: string;
}

export interface CalDavDiscoveredCalendar {
  url: string;
  displayName: string;
  supportsEvents: boolean;
  supportsTasks: boolean;
}

export interface CalDavTestResult {
  ok: boolean;
  message: string;
  calendars: CalDavDiscoveredCalendar[];
}

export interface CalDavSyncResult {
  ok: boolean;
  eventsSynced: number;
  tasksPulled: number;
  tasksPushed: number;
  /** Tasks were part of the run (task sync on): the two counts above are real, even at 0. */
  tasksSynced: boolean;
  /**
   * How many sources failed when the run ended without a connection error (`message` is then an
   * English fallback); 0 when it succeeded or when `message` is the error text itself.
   */
  failedSources: number;
  message: string;
}

export type CalendarParticipationStatus =
  | 'needsAction'
  | 'accepted'
  | 'tentative'
  | 'declined'
  | 'delegated';

export interface CalendarParticipantDto {
  address: string;
  name: string;
  status: CalendarParticipationStatus;
  role: string;
}

export interface CalDavCalendarSummaryDto {
  id: string;
  name: string;
  accountId: string;
  accountLabel: string;
  readOnly: boolean;
  showEvents: boolean;
  alarms: boolean;
  color: string;
}

export interface ExternalCalendarEventDto {
  id: string;
  title: string;
  date: string;
  startTime?: string;
  endTime?: string;
  allDay: boolean;
  calendarName: string;
  location: string;
  description: string;
  calendarId?: string;
  uid?: string;
  instance?: string;
  endDate?: string;
  readOnly?: boolean;
  recurring?: boolean;
  recurrenceRule?: string;
  reminderMinutes?: number;
  color?: string;
  organizer?: CalendarParticipantDto;
  attendees?: CalendarParticipantDto[];
  myStatus?: CalendarParticipationStatus;
  isOrganizer?: boolean;
}

export interface CalDavEventListResult {
  events: ExternalCalendarEventDto[];
  calendars: CalDavCalendarSummaryDto[];
}

export interface CalDavCreateEventPayload {
  calendarId: string;
  title: string;
  date: string;
  endDate?: string;
  allDay?: boolean;
  startTime?: string;
  endTime?: string;
  location?: string;
  description?: string;
  recurrenceRule?: string;
  reminderMinutes?: number | null;
  invitees?: string[];
}

export interface CalDavUpdateEventPayload {
  calendarId: string;
  uid: string;
  instance?: string;
  title?: string;
  date?: string;
  endDate?: string;
  allDay?: boolean;
  startTime?: string;
  endTime?: string;
  location?: string;
  description?: string;
  recurrenceRule?: string;
  reminderMinutes?: number | null;
  invitees?: string[];
}

export interface CalDavDeleteEventPayload {
  calendarId: string;
  uid: string;
  instance?: string;
}

export interface CalDavRsvpEventPayload {
  calendarId: string;
  uid: string;
  instance?: string;
  status: 'accepted' | 'tentative' | 'declined';
}

export interface CalDavEventMutationResult {
  ok: boolean;
  synced: boolean;
  uid: string;
  calendarId: string;
  message: string;
}

export const DEFAULT_CALDAV_CONFIG: CalDavConfigDto = {
  enabled: false,
  serverUrl: '',
  username: '',
  hasPassword: false,
  emailAddresses: [],
  calendarUrl: '',
  taskListUrl: '',
  icsFeedUrls: [],
  syncTasksBidirectional: false,
  alarmsEnabled: true,
  extraAccounts: [],
  lastSyncedAt: '',
};

export interface SyncthingConfigDto {
  apiUrl: string;
  folderId: string;
  hasApiKey: boolean;
  hasStignore: boolean;
}

export interface SaveSyncthingConfigPayload {
  apiUrl: string;
  apiKey?: string | null;
  clearApiKey?: boolean;
  folderId: string;
}

export interface SyncthingStatusDto {
  ok: boolean;
  state: string;
  folderId: string;
  folderLabel: string;
  completionPercent: number;
  needFiles: number;
  globalFiles: number;
  needBytes: number;
  globalBytes: number;
  connectedDevices: number;
  errors: number;
  message: string;
}

export interface SyncthingStignoreResult {
  written: boolean;
  path: string;
  alreadyExisted: boolean;
}

export const DEFAULT_SYNCTHING_CONFIG: SyncthingConfigDto = {
  apiUrl: 'http://127.0.0.1:8384',
  folderId: '',
  hasApiKey: false,
  hasStignore: false,
};

// Wave 11B: Scheduled AI Conversations & Webhook Automation DTOs
export type ScheduleCadenceKind = 'daily' | 'weekly' | 'monthly' | 'interval';
export type AutomationTargetMode = 'journal' | 'page';

export const DEFAULT_WEBHOOK_PORT = 39481;

export interface AutomationOkDto {
  ok: boolean;
}

export interface ScheduleRuleDto {
  id: string;
  name: string;
  enabled: boolean;
  prompt: string;
  kind: ScheduleCadenceKind;
  hour: number;
  minute: number;
  weekday: number;
  dayOfMonth: number;
  intervalMinutes: number;
  targetMode: AutomationTargetMode;
  targetPageTitle: string;
  nextRunAt: string;
  isDue: boolean;
  lastRunAt: string;
  lastStatus: string;
  lastError: string;
}

export interface ScheduleListDto {
  rules: ScheduleRuleDto[];
  dueCount: number;
}

export interface ScheduleRuleInput {
  id?: string;
  name: string;
  enabled: boolean;
  prompt: string;
  kind: ScheduleCadenceKind;
  hour: number;
  minute: number;
  weekday: number;
  dayOfMonth: number;
  intervalMinutes: number;
  targetMode: AutomationTargetMode;
  targetPageTitle: string;
}

export interface ScheduleRunResultDto {
  ok: boolean;
  outputPagePath: string;
  replyPreview: string;
  message: string;
}

export interface ScheduleDueResultDto {
  dueIds: string[];
  rules: ScheduleRuleDto[];
}

export interface WebhookRuleDto {
  id: string;
  name: string;
  enabled: boolean;
  maskedToken: string;
  endpointPreview: string;
  prompt: string;
  targetMode: AutomationTargetMode;
  targetPageTitle: string;
  minIntervalSeconds: number;
  lastTriggeredAt: string;
  triggerCount: number;
  lastStatus: string;
}

export interface WebhookListDto {
  listenerEnabled: boolean;
  listenerRunning: boolean;
  listenPort: number;
  baseUrl: string;
  hooks: WebhookRuleDto[];
}

export interface WebhookRuleInput {
  id?: string;
  name: string;
  enabled: boolean;
  prompt: string;
  targetMode: AutomationTargetMode;
  targetPageTitle: string;
  minIntervalSeconds: number;
  rotateToken?: boolean;
}

export interface WebhookSaveResultDto {
  rule: WebhookRuleDto;
  createdToken?: string;
  endpointUrl?: string;
}

export interface WebhookTriggerResultDto {
  ok: boolean;
  statusCode: number;
  outputPagePath: string;
  bodyKind: string;
  preview: string;
  message: string;
}

export const DEFAULT_SCHEDULE_LIST: ScheduleListDto = {
  rules: [],
  dueCount: 0,
};

export const DEFAULT_WEBHOOK_LIST: WebhookListDto = {
  listenerEnabled: false,
  listenerRunning: false,
  listenPort: DEFAULT_WEBHOOK_PORT,
  baseUrl: `http://127.0.0.1:${DEFAULT_WEBHOOK_PORT}`,
  hooks: [],
};

// Wave 10: Live Sandboxed Luau Extensions VM, ViewTree & Exercise Catalog DTOs
export interface ExtensionCommandRefDto {
  id: string;
  label: string;
}

export interface ExtensionViewRefDto {
  id: string;
  title: string;
}

export interface ExtensionRuntimeDto {
  id: string;
  name: string;
  description: string;
  builtin: boolean;
  enabled: boolean;
  permissions: string[];
  path?: string;
  commands: ExtensionCommandRefDto[];
  views: ExtensionViewRefDto[];
  errors: string[];
  /** Its reactions were stopped on this device: `writes`, `model` or `answers`. */
  reactionsStopped?: string;
  /** Loaded for this run of the app (`brulion-cli app load`): who sent it. */
  live?: string;
}

export interface ExtVmListDto {
  available: boolean;
  vmVersion: string;
  extensions: ExtensionRuntimeDto[];
  activeVaultPath: string | null;
}

export interface ExtTimerDto {
  extensionId: string;
  seconds: number;
  label: string;
  message: string;
}

export interface ExtStatDto {
  label: string;
  value: string;
  tone: string;
}

export interface ExtSelectOptionDto {
  label: string;
  value: unknown;
}

export type ExtMenuTargetDto =
  | { kind: 'action'; actionId: string; payload: Record<string, unknown> }
  | { kind: 'view'; viewId: string; params: Record<string, unknown> }
  | { kind: 'command'; commandId: string }
  | { kind: 'page'; page: string; line: number }
  | { kind: 'journal'; date: string };

export interface ExtMenuItemDto {
  label: string;
  icon: string;
  target: ExtMenuTargetDto;
}

export interface ExtTabItemDto {
  label: string;
  icon: string;
  viewId: string;
  params: Record<string, unknown>;
  selected: boolean;
}

export interface ExtPagerStepDto {
  label: string;
  viewId: string;
  params: Record<string, unknown>;
}

export interface ExtHeatCellDto {
  level: number;
  text: string;
}

export interface ExtHeatmapRowDto {
  label: string;
  note: string;
  cells: ExtHeatCellDto[];
}

export interface ExtChartSeriesDto {
  name: string;
  values: Array<number | null>;
}

export interface ExtMonthDayDto {
  date: string;
  day: number;
  state: string;
  actionId?: string;
  payload?: Record<string, unknown>;
  menu: ExtMenuItemDto[];
}

export interface ExtPictureDto {
  src: string;
  alt: string;
  caption: string;
  web: boolean;
  host: string;
}

export type ExtNodeDto =
  | { type: 'stack'; children: ExtNodeDto[] }
  | { type: 'card'; children: ExtNodeDto[] }
  | { type: 'row'; children: ExtNodeDto[]; bare: boolean }
  | { type: 'grid'; columns: number; children: ExtNodeDto[] }
  | { type: 'header'; title: string; text: string; button?: ExtNodeDto }
  | { type: 'tabs'; label: string; selected: string; items: ExtTabItemDto[] }
  | {
      type: 'pager';
      title: string;
      previous?: ExtPagerStepDto;
      next?: ExtPagerStepDto;
      reset?: ExtPagerStepDto;
    }
  | { type: 'heading'; text: string; level: number }
  | { type: 'text'; text: string; icon: string; tone: string; muted: boolean }
  | { type: 'markdown'; text: string; size: string; center: boolean; muted: boolean }
  | { type: 'stats'; items: ExtStatDto[] }
  | {
      type: 'button';
      label: string;
      actionId: string;
      payload: Record<string, unknown>;
      primary: boolean;
      tone: string;
      icon: string;
      hint: string;
      key: string;
    }
  | {
      type: 'openView';
      label: string;
      viewId: string;
      params: Record<string, unknown>;
      primary: boolean;
      tone: string;
      icon: string;
      styled: boolean;
    }
  | { type: 'runCommand'; label: string; commandId: string; icon: string }
  | { type: 'link'; label: string; page: string; line: number }
  | { type: 'menu'; label: string; items: ExtMenuItemDto[] }
  | {
      type: 'checkbox';
      label: string;
      checked: boolean;
      state: string;
      actionId: string;
      payload: Record<string, unknown>;
      menu: ExtMenuItemDto[];
    }
  | {
      type: 'stepper';
      value: number;
      step: number;
      unit: string;
      actionId: string;
      payload: Record<string, unknown>;
    }
  | {
      type: 'input';
      label: string;
      value: string;
      placeholder: string;
      submit: string;
      multiline: boolean;
      keep: boolean;
      actionId: string;
      payload: Record<string, unknown>;
    }
  | {
      type: 'select';
      label: string;
      selected: number;
      options: ExtSelectOptionDto[];
      actionId: string;
      payload: Record<string, unknown>;
    }
  | {
      type: 'slider';
      label: string;
      value: number;
      min: number;
      max: number;
      step: number;
      unit: string;
      actionId: string;
      payload: Record<string, unknown>;
    }
  | {
      type: 'date';
      label: string;
      value: string;
      actionId: string;
      payload: Record<string, unknown>;
    }
  | {
      type: 'toggle';
      label: string;
      on: boolean;
      actionId: string;
      payload: Record<string, unknown>;
    }
  | { type: 'progress'; label: string; value: number; max: number; tone: string }
  | { type: 'table'; columns: string[]; rows: string[][] }
  | { type: 'heatmap'; label: string; columns: string[]; rows: ExtHeatmapRowDto[]; notes: boolean }
  | { type: 'chart'; kind: string; title: string; labels: string[]; series: ExtChartSeriesDto[] }
  | { type: 'month'; month: string; label: string; days: ExtMonthDayDto[] }
  | { type: 'pictures'; label: string; items: ExtPictureDto[] }
  | { type: 'timer'; stopLabel: string }
  | { type: 'badge'; label: string; tone: string }
  | { type: 'list'; items: string[] }
  | { type: 'alert'; title: string; text: string; tone: string }
  | { type: 'divider' }
  | { type: 'empty'; title: string; text: string; icon: string };

export interface ExtViewResultDto {
  extensionId: string;
  viewId: string;
  title: string;
  root: ExtNodeDto;
  logs: string[];
  elapsedMs: number;
  timer?: ExtTimerDto;
  error?: string;
}

export type ExtSuspendedQuestionDto = ExtensionQuestionDto & {
  defaultValue?: string;
  isWasm?: boolean;
};

export interface ExtActionResultDto {
  ok: boolean;
  view: ExtViewResultDto;
  toast?: string;
  toastTone?: string;
  mutatedPaths: string[];
  openPage?: string;
  question?: ExtSuspendedQuestionDto;
  error?: string;
}

export interface ExtCommandResultDto {
  ok: boolean;
  output: string;
  value: unknown;
  logs: string[];
  toast?: string;
  toastTone?: string;
  /** The page the message's button opens. */
  openPage?: string;
  mutatedPaths: string[];
  elapsedMs: number;
  question?: ExtSuspendedQuestionDto;
  error?: string;
}

export interface ExtConsoleResultDto {
  ok: boolean;
  status: string;
  output: string;
  value: unknown;
  logs: string[];
  elapsedMs: number;
  mutatedPaths: string[];
  error?: string;
}

export interface ExerciseMuscleGroupDto {
  id: string;
  label: string;
  count: number;
}

export interface ExerciseItemDto {
  id: string;
  name: string;
  namePl: string;
  nameEn: string;
  aliases: string[];
  primaryMuscles: string[];
  primaryMuscleLabels: string[];
  secondaryMuscles: string[];
  secondaryMuscleLabels: string[];
  equipment: string;
  equipmentLabel: string;
  category: string;
  categoryLabel: string;
  level: string;
  levelLabel: string;
  instructions: string[];
  /** free-exercise-db frames (start, end) as `https://` addresses; absent when none. */
  pictures?: string[];
}

export interface ExerciseSearchResultDto {
  total: number;
  locale: string;
  muscles: ExerciseMuscleGroupDto[];
  items: ExerciseItemDto[];
}

export interface ExtVmRenderViewOptions {
  extensionId: string;
  viewId?: string;
  locale?: string;
  theme?: string;
  params?: Record<string, unknown>;
}

export interface ExtVmDispatchActionOptions {
  extensionId: string;
  viewId?: string;
  actionId: string;
  payload?: Record<string, unknown>;
  formState?: Record<string, unknown>;
}

export interface ExtVmRunCommandOptions {
  extensionId: string;
  commandId: string;
  args?: Record<string, unknown>;
  /** The name of the page on screen (`ctx.page`). */
  page?: string;
}

export interface ExtVmExercisesSearchOptions {
  query?: string;
  muscleGroup?: string;
  locale?: string;
  limit?: number;
}

export const DEFAULT_EXT_VM_LIST: ExtVmListDto = {
  available: false,
  vmVersion: '',
  extensions: [],
  activeVaultPath: null,
};

const DEFAULT_ANDROID_PERMISSIONS: AndroidPermissionsState = {
  allFiles: true,
  notifications: true,
  exactAlarms: true,
  fullScreenIntent: true,
};

export function isDesktopTauri(platform: PlatformKind): boolean {
  return isTauriRuntime() && platform !== 'android' && platform !== 'ios' && platform !== 'web';
}

export function isAndroidTauri(platform: PlatformKind): boolean {
  return isTauriRuntime() && platform === 'android';
}

export function isSafeExternalUrl(url: string): boolean {
  const lower = url.trim().toLowerCase();
  return SAFE_EXTERNAL_URL_PREFIXES.some((prefix) => lower.startsWith(prefix));
}

function hasPassthroughAssetScheme(url: string): boolean {
  const lower = url.trim().toLowerCase();
  return PASSTHROUGH_ASSET_URL_PREFIXES.some((prefix) => lower.startsWith(prefix));
}

function openUrlInBrowser(url: string): void {
  if (typeof window !== 'undefined' && typeof window.open === 'function') {
    window.open(url, '_blank', 'noopener,noreferrer');
  }
}

export function safeUnlisten(fn: UnlistenFn | null | undefined): void {
  if (!fn) {
    return;
  }
  try {
    void Promise.resolve(fn()).catch(() => {});
  } catch {
    // Ignore listener teardown errors outside an active Tauri webview.
  }
}

function safeUnregister(handle: PluginListener | null | undefined): void {
  if (!handle) {
    return;
  }
  try {
    void Promise.resolve(handle.unregister()).catch(() => {});
  } catch {
    // Ignore plugin listener teardown errors outside an active Tauri webview.
  }
}

/**
 * Opens the native desktop directory picker via `tauri-plugin-dialog` (`plugin:dialog|open`).
 * Returns `null` when cancelled, unavailable, or outside a Tauri runtime.
 */
export async function pickVaultDirectory(
  options?: PickVaultDirectoryOptions,
): Promise<string | null> {
  if (!isTauriRuntime()) {
    return null;
  }

  const dialogOptions: {
    directory: true;
    multiple: false;
    defaultPath?: string;
    title?: string;
  } = {
    directory: true,
    multiple: false,
  };

  if (options?.defaultPath) {
    dialogOptions.defaultPath = options.defaultPath;
  }
  if (options?.title) {
    dialogOptions.title = options.title;
  }

  try {
    const selected = await invoke<string | string[] | null>('plugin:dialog|open', {
      options: dialogOptions,
    });
    if (typeof selected === 'string') {
      const trimmed = selected.trim();
      return trimmed.length > 0 ? trimmed : null;
    }
    if (Array.isArray(selected)) {
      const first = selected.find(
        (entry): entry is string => typeof entry === 'string' && entry.trim().length > 0,
      );
      return first ? first.trim() : null;
    }
    return null;
  } catch {
    return null;
  }
}

function normalizeDialogExtensions(rawExtensions?: string[]): string[] {
  if (!Array.isArray(rawExtensions)) {
    return [];
  }
  const seen = new Set<string>();
  const out: string[] = [];
  for (const raw of rawExtensions) {
    if (typeof raw !== 'string') continue;
    const trimmed = raw.trim();
    if (!trimmed) continue;
    const dotIdx = trimmed.lastIndexOf('.');
    const ext = (dotIdx >= 0 ? trimmed.slice(dotIdx + 1) : trimmed)
      .replace(/^\*+/, '')
      .toLowerCase();
    if (/^[a-z0-9]{1,12}$/.test(ext) && !seen.has(ext)) {
      seen.add(ext);
      out.push(ext);
    }
  }
  return out;
}

/**
 * Opens the native file picker via `tauri-plugin-dialog` (`plugin:dialog|open`).
 * Returns `null` when cancelled, unavailable, or outside a Tauri runtime.
 */
export async function pickImportFile(options?: PickImportFileOptions): Promise<string | null> {
  if (!isTauriRuntime()) {
    return null;
  }

  const normalizedExts = normalizeDialogExtensions(options?.extensions);
  const dialogOptions: {
    directory: false;
    multiple: false;
    defaultPath?: string;
    title?: string;
    filters?: Array<{ name: string; extensions: string[] }>;
  } = {
    directory: false,
    multiple: false,
  };

  if (options?.defaultPath) {
    dialogOptions.defaultPath = options.defaultPath;
  }
  if (options?.title) {
    dialogOptions.title = options.title;
  }
  if (normalizedExts.length > 0) {
    dialogOptions.filters = [
      {
        name: options?.filterName?.trim() || 'Supported files',
        extensions: normalizedExts,
      },
    ];
  }

  try {
    const selected = await invoke<string | string[] | null>('plugin:dialog|open', {
      options: dialogOptions,
    });
    if (typeof selected === 'string') {
      const trimmed = selected.trim();
      return trimmed.length > 0 ? trimmed : null;
    }
    if (Array.isArray(selected)) {
      const first = selected.find(
        (entry): entry is string => typeof entry === 'string' && entry.trim().length > 0,
      );
      return first ? first.trim() : null;
    }
    return null;
  } catch {
    return null;
  }
}

/**
 * Reveals or opens a local file or directory path in the host OS file manager via
 * `tauri-plugin-opener` (`plugin:opener|reveal_item_in_dir`, falling back to `open_path`).
 * Returns `false` outside a Tauri runtime or when the host rejects the call.
 */
export async function openExternalPath(path: string): Promise<boolean> {
  const trimmed = path.trim();
  if (!trimmed || !isTauriRuntime()) {
    return false;
  }

  try {
    await invoke<void>('plugin:opener|reveal_item_in_dir', { paths: [trimmed] });
    return true;
  } catch {
    try {
      await invoke<void>('plugin:opener|open_path', { path: trimmed });
      return true;
    } catch {
      return false;
    }
  }
}

/**
 * Opens an external URL (`https://`, `http://`, `mailto:`) via `tauri-plugin-opener` on Tauri,
 * falling back to `window.open` on web or if the native opener fails.
 */
export async function openExternalUrl(url: string): Promise<void> {
  const trimmed = url.trim();
  if (!isSafeExternalUrl(trimmed)) {
    return;
  }

  if (isTauriRuntime()) {
    try {
      await invoke<void>('plugin:opener|open_url', { url: trimmed });
      return;
    } catch {
      // Fall back to standard browser opening if opener fails.
    }
  }

  openUrlInBrowser(trimmed);
}

/**
 * Resolves a vault attachment URL for `<img>` / media rendering.
 * Preserves existing `data:`/`blob:`/`http:`/`https:`/`asset:` preview URLs and converts
 * relative vault paths through Tauri's asset protocol (`convertFileSrc`) when in Tauri.
 */
export function resolveVaultAssetUrl(
  vaultPath: string,
  relPath: string,
  previewUrl?: string,
): string | undefined {
  if (typeof previewUrl === 'string' && hasPassthroughAssetScheme(previewUrl)) {
    return previewUrl.trim();
  }

  if (!isTauriRuntime()) {
    return undefined;
  }

  const trimmedVault = vaultPath.trim();
  const cleanRel = relPath
    .trim()
    .replace(/^(?:\.[\\/])+/, '')
    .replace(/^[\\/]+/, '');
  if (!trimmedVault || !cleanRel) {
    return undefined;
  }

  const sep = trimmedVault.includes('\\') && !trimmedVault.includes('/') ? '\\' : '/';
  const normalizedRel =
    sep === '\\' ? cleanRel.replaceAll('/', '\\') : cleanRel.replaceAll('\\', '/');
  const cleanVault = trimmedVault === '/' ? '/' : trimmedVault.replace(/[\\/]+$/, '');
  if (!cleanVault) {
    return undefined;
  }

  const fullPath = cleanVault === '/' ? `/${normalizedRel}` : `${cleanVault}${sep}${normalizedRel}`;
  try {
    return convertFileSrc(fullPath);
  } catch {
    return undefined;
  }
}

/**
 * Reads the persisted desktop close-to-tray preference (defaults to `true`, matching Rust).
 */
export function getStoredCloseToTray(): boolean {
  try {
    if (typeof window === 'undefined' || !window.localStorage) {
      return true;
    }
    const raw = window.localStorage.getItem(CLOSE_TO_TRAY_STORAGE_KEY);
    if (raw === 'false' || raw === '0') {
      return false;
    }
    return true;
  } catch {
    return true;
  }
}

/**
 * Persists the close-to-tray setting locally and notifies the native Tauri tray state.
 */
export async function setCloseToTray(enabled: boolean): Promise<void> {
  try {
    if (typeof window !== 'undefined' && window.localStorage) {
      window.localStorage.setItem(CLOSE_TO_TRAY_STORAGE_KEY, enabled ? 'true' : 'false');
    }
  } catch {
    // Ignore restricted/private storage environments.
  }

  if (!isTauriRuntime()) {
    return;
  }

  try {
    await invoke<void>('set_close_to_tray', { enabled });
  } catch {
    // Ignore host errors when tray command is unavailable.
  }
}

const QUIT_LIVENESS_CHANNEL = 'brulion:quit-liveness';
/** How often a window waiting after "Discard" checks that another asking window is still alive. */
const QUIT_LIVENESS_INTERVAL_MS = 2_000;
/** How long a liveness ping waits for an asking window to answer before taking the quit for off. */
const QUIT_LIVENESS_TIMEOUT_MS = 350;

let quitLivenessSeq = 0;

function nextQuitPeerId(): string {
  quitLivenessSeq += 1;
  return `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}-${quitLivenessSeq}`;
}

type QuitLivenessMessage =
  | { type: 'asking'; from: string }
  | { type: 'discarded'; from: string }
  | { type: 'done'; from: string }
  | { type: 'started'; from: string }
  | { type: 'ping'; from: string; id: number }
  | { type: 'pong'; from: string; to: string; id: number };

function isQuitLivenessMessage(value: unknown): value is QuitLivenessMessage {
  if (value === null || typeof value !== 'object') return false;
  const msg = value as { type?: unknown; from?: unknown; to?: unknown; id?: unknown };
  if (typeof msg.from !== 'string' || msg.from.length === 0) return false;
  switch (msg.type) {
    case 'asking':
    case 'discarded':
    case 'done':
    case 'started':
      return true;
    case 'ping':
      return typeof msg.id === 'number' && Number.isFinite(msg.id);
    case 'pong':
      return (
        typeof msg.to === 'string' &&
        msg.to.length > 0 &&
        typeof msg.id === 'number' &&
        Number.isFinite(msg.id)
      );
    default:
      return false;
  }
}

interface QuitLivenessChannel {
  post(message: QuitLivenessMessage): void;
  close(): void;
}

function logQuitLivenessFailure(context: string, err: unknown): void {
  const reason = err instanceof Error ? err.message : String(err);
  void diagLogEvent('app', 'warning', `quit liveness (${context}): ${reason}`);
}

/**
 * Cross-window channel for quit-question liveness: `BroadcastChannel` where available, falling back
 * to `localStorage` `storage` events (which reach every other window of the same origin), or a
 * no-op channel when neither is available.
 */
function openQuitLivenessChannel(
  selfId: string,
  onMessage: (message: QuitLivenessMessage) => void,
): QuitLivenessChannel {
  const deliver = (value: unknown) => {
    if (!isQuitLivenessMessage(value) || value.from === selfId) return;
    onMessage(value);
  };

  if (typeof BroadcastChannel === 'function') {
    try {
      const channel = new BroadcastChannel(QUIT_LIVENESS_CHANNEL);
      channel.onmessage = (event: MessageEvent) => deliver(event.data);
      // Node's BroadcastChannel (tests) would otherwise keep the process alive.
      (channel as unknown as { unref?: () => void }).unref?.();
      let closed = false;
      return {
        post(message) {
          if (closed) return;
          try {
            channel.postMessage(message);
          } catch (err) {
            logQuitLivenessFailure('broadcast post', err);
          }
        },
        close() {
          if (closed) return;
          closed = true;
          channel.onmessage = null;
          try {
            channel.close();
          } catch (err) {
            logQuitLivenessFailure('broadcast close', err);
          }
        },
      };
    } catch (err) {
      logQuitLivenessFailure('broadcast open', err);
    }
  }

  if (typeof window !== 'undefined' && typeof window.addEventListener === 'function') {
    const onStorage = (event: StorageEvent) => {
      if (event.key !== QUIT_LIVENESS_CHANNEL || !event.newValue) return;
      try {
        deliver((JSON.parse(event.newValue) as { message?: unknown }).message);
      } catch (err) {
        logQuitLivenessFailure('storage parse', err);
      }
    };
    window.addEventListener('storage', onStorage);
    let sent = 0;
    return {
      post(message) {
        try {
          sent += 1;
          window.localStorage.setItem(
            QUIT_LIVENESS_CHANNEL,
            JSON.stringify({ message, n: `${selfId}:${sent}` }),
          );
        } catch (err) {
          logQuitLivenessFailure('storage write', err);
        }
      },
      close() {
        window.removeEventListener('storage', onStorage);
      },
    };
  }

  return { post() {}, close() {} };
}

/**
 * Subscribes to desktop `brulion://quit-requested`, flushes via `onFlush`, and always answers:
 * `quit_app` when `mayQuit` says `true` at once, also when the flush failed. Else the user is being
 * asked, which takes longer than the shell waits: `quit_hold` keeps the app, and `quit_request`
 * quits once they answer `true`.
 *
 * With that the shell asks every window once more, and the quit goes on until one of them is told to
 * stay: that window says so to all (`QUIT_CALLED_OFF_EVENT`), and `onCalledOff` hears whether this
 * one still asks about it. What was answered for that quit counts for no other — including when the
 * process that draws another asking window dies or unloads without answering.
 */
export function subscribeQuitRequested(
  onFlush: () => Promise<void> | void,
  mayQuit: () => true | Promise<boolean> = () => true,
  onCalledOff: (isAsking: boolean) => void = () => {},
): () => void {
  if (!isTauriRuntime()) {
    return () => {};
  }

  const selfId = nextQuitPeerId();
  let disposed = false;
  const stops: UnlistenFn[] = [];
  const hear = (event: string, onHeard: () => void) => {
    listen<void>(event, () => {
      if (!disposed) onHeard();
    })
      .then((stop) => {
        if (disposed) safeUnlisten(stop);
        else stops.push(stop);
      })
      .catch(() => {
        // Ignore event plugin setup errors when unavailable.
      });
  };
  let quitting = false;
  // The question on the screen, and the shell's word that the app waits for it.
  let question: { held: Promise<unknown> } | null = null;
  // This window answered "Discard" and invoked `quit_request`; waiting for the quit to end or call off.
  let waitingAfterDiscard = false;
  // True between invoking `quit_request` and receiving our own `QUIT_REQUESTED_EVENT` round-trip.
  let ownQuitRequestPending = false;
  // Peer windows known to be asking about the current quit.
  const knownAskers = new Set<string>();
  let pingSeq = 0;
  let watchdogTimer: ReturnType<typeof setTimeout> | null = null;
  let activeProbe: {
    id: number;
    timer: ReturnType<typeof setTimeout>;
    resolve: (alive: boolean) => void;
    promise: Promise<boolean>;
  } | null = null;

  const hold = () => Promise.allSettled([invoke<void>('quit_hold')]);

  const stopLiveness = () => {
    if (watchdogTimer !== null) {
      clearTimeout(watchdogTimer);
      watchdogTimer = null;
    }
    if (activeProbe !== null) {
      const probe = activeProbe;
      activeProbe = null;
      clearTimeout(probe.timer);
      probe.resolve(false);
    }
  };

  const resolveProbe = (alive: boolean) => {
    if (activeProbe === null) return;
    const probe = activeProbe;
    activeProbe = null;
    clearTimeout(probe.timer);
    probe.resolve(alive);
  };

  const callOffLocal = () => {
    if (disposed || !waitingAfterDiscard) return;
    waitingAfterDiscard = false;
    ownQuitRequestPending = false;
    knownAskers.clear();
    stopLiveness();
    onCalledOff(false);
  };

  const emitCalledOffSafely = () => {
    try {
      void Promise.resolve(emit(QUIT_CALLED_OFF_EVENT)).catch((err: unknown) => {
        logQuitLivenessFailure('emit quit-called-off', err);
      });
    } catch (err) {
      logQuitLivenessFailure('emit quit-called-off', err);
    }
  };

  const probeAskers = (): Promise<boolean> => {
    if (disposed || !waitingAfterDiscard || knownAskers.size === 0) {
      return Promise.resolve(true);
    }
    if (activeProbe !== null) {
      return activeProbe.promise;
    }
    pingSeq += 1;
    const id = pingSeq;
    let resolveFn!: (alive: boolean) => void;
    const promise = new Promise<boolean>((resolve) => {
      resolveFn = resolve;
    });
    const timer = setTimeout(() => {
      if (activeProbe?.id !== id) return;
      activeProbe = null;
      resolveFn(false);
    }, QUIT_LIVENESS_TIMEOUT_MS);
    activeProbe = { id, timer, resolve: resolveFn, promise };
    channel.post({ type: 'ping', from: selfId, id });
    return promise;
  };

  const checkAskersAndReschedule = () => {
    void probeAskers().then((alive) => {
      if (disposed || !waitingAfterDiscard) return;
      if (!alive) {
        callOffLocal();
        return;
      }
      scheduleWatchdog();
    });
  };

  const scheduleWatchdog = () => {
    if (disposed || !waitingAfterDiscard || knownAskers.size === 0 || watchdogTimer !== null) {
      return;
    }
    watchdogTimer = setTimeout(() => {
      watchdogTimer = null;
      if (disposed || !waitingAfterDiscard || knownAskers.size === 0) return;
      checkAskersAndReschedule();
    }, QUIT_LIVENESS_INTERVAL_MS);
  };

  const channel = openQuitLivenessChannel(selfId, (msg) => {
    if (disposed) return;
    switch (msg.type) {
      case 'asking': {
        knownAskers.add(msg.from);
        if (waitingAfterDiscard) {
          scheduleWatchdog();
        }
        break;
      }
      case 'discarded': {
        knownAskers.delete(msg.from);
        if (knownAskers.size === 0) {
          if (watchdogTimer !== null) {
            clearTimeout(watchdogTimer);
            watchdogTimer = null;
          }
          resolveProbe(true);
        }
        break;
      }
      case 'done': {
        knownAskers.delete(msg.from);
        if (waitingAfterDiscard && knownAskers.size === 0 && !ownQuitRequestPending) {
          callOffLocal();
        }
        break;
      }
      case 'started': {
        // Another window just (re)loaded — e.g. after its WebView process died and recovered.
        if (waitingAfterDiscard && knownAskers.size > 0 && !ownQuitRequestPending) {
          if (watchdogTimer !== null) {
            clearTimeout(watchdogTimer);
            watchdogTimer = null;
          }
          checkAskersAndReschedule();
        }
        break;
      }
      case 'ping': {
        if (question !== null || ownQuitRequestPending || (quitting && !waitingAfterDiscard)) {
          channel.post({ type: 'pong', from: selfId, to: msg.from, id: msg.id });
        }
        break;
      }
      case 'pong': {
        if (msg.to === selfId && activeProbe?.id === msg.id) {
          resolveProbe(true);
        }
        break;
      }
    }
  });
  channel.post({ type: 'started', from: selfId });

  const releaseIfAsking = () => {
    if (question === null) return;
    question = null;
    knownAskers.clear();
    channel.post({ type: 'done', from: selfId });
    emitCalledOffSafely();
  };

  const onPageHide = () => {
    if (!disposed) {
      releaseIfAsking();
    }
  };
  if (typeof window !== 'undefined' && typeof window.addEventListener === 'function') {
    window.addEventListener('pagehide', onPageHide);
  }

  const ask = async (answer: Promise<boolean>) => {
    const mine = { held: hold() };
    question = mine;
    channel.post({ type: 'asking', from: selfId });
    const leave = await answer;
    // (Another window was told to stay, and this question went with that.)
    if (question !== mine || disposed) return;
    question = null;
    if (!leave) {
      knownAskers.clear();
      channel.post({ type: 'done', from: selfId });
      await emit(QUIT_CALLED_OFF_EVENT);
      return;
    }
    waitingAfterDiscard = true;
    ownQuitRequestPending = true;
    try {
      // (The shell takes its calls in no fixed order: held after it, the quit would be off.)
      await mine.held;
      if (disposed || !waitingAfterDiscard) return;
      channel.post({ type: 'discarded', from: selfId });
      await invoke<void>('quit_request');
      if (!disposed && waitingAfterDiscard && knownAskers.size > 0) {
        scheduleWatchdog();
      }
    } catch (err) {
      waitingAfterDiscard = false;
      ownQuitRequestPending = false;
      knownAskers.clear();
      stopLiveness();
      onCalledOff(false);
      throw err;
    }
  };

  hear(QUIT_REQUESTED_EVENT, () => {
    if (quitting) return;
    if (question) {
      // The same quit, asked for once more by another window or the user: one answer is for both.
      question.held = Promise.all([question.held, hold()]);
      channel.post({ type: 'asking', from: selfId });
      return;
    }
    quitting = true;
    const isOwnRoundTrip = ownQuitRequestPending;
    ownQuitRequestPending = false;
    void (async () => {
      if (waitingAfterDiscard && !isOwnRoundTrip && knownAskers.size > 0) {
        const alive = await probeAskers();
        if (disposed) {
          quitting = false;
          return;
        }
        if (!alive) {
          callOffLocal();
        }
      }
      let answer: true | Promise<boolean> = true;
      try {
        await onFlush();
        answer = mayQuit();
      } catch {
        // Always complete the quit handshake even if flushing fails.
      }
      if (disposed) {
        quitting = false;
        return;
      }
      // The app may stay, for this window or for another one, and be asked to quit again: as soon as
      // the shell has this answer, which is before it is known here. (What was asked up to now, this
      // answers.)
      quitting = false;
      try {
        if (answer === true) {
          await invoke<void>('quit_app');
          if (!disposed && waitingAfterDiscard && knownAskers.size > 0) {
            scheduleWatchdog();
          }
        } else {
          await ask(answer);
        }
      } catch {
        // Ignore errors if the app is already exiting.
      }
    })();
  });
  hear(QUIT_CALLED_OFF_EVENT, () => {
    const isAsking = question !== null;
    question = null;
    waitingAfterDiscard = false;
    ownQuitRequestPending = false;
    knownAskers.clear();
    stopLiveness();
    onCalledOff(isAsking);
  });

  return () => {
    if (disposed) return;
    disposed = true;
    releaseIfAsking();
    waitingAfterDiscard = false;
    ownQuitRequestPending = false;
    knownAskers.clear();
    stopLiveness();
    if (typeof window !== 'undefined' && typeof window.removeEventListener === 'function') {
      window.removeEventListener('pagehide', onPageHide);
    }
    channel.close();
    stops.splice(0).forEach(safeUnlisten);
  };
}

/**
 * A note's window: before its notebook is left, `save` saves what is typed there, and the shell,
 * which waits a moment for it, hears that it is done — also when it could not be saved.
 */
export function subscribeNotebookLeaving(save: () => Promise<void>): () => void {
  if (!isTauriRuntime()) return () => {};
  let isDisposed = false;
  let unlisten: UnlistenFn | null = null;
  const logFailure = (err: unknown) => {
    const reason = err instanceof Error ? err.message : String(err);
    void diagLogEvent('app', 'warning', `a note's window and the notebook left: ${reason}`);
  };
  const answer = async (id: number) => {
    try {
      await save();
    } finally {
      await invoke<void>('notebook_window_saved', { id });
    }
  };
  listen<{ id: number }>(NOTEBOOK_LEAVING_EVENT, ({ payload }) => {
    if (!isDisposed) answer(payload.id).catch(logFailure);
  }).then((stop) => {
    if (isDisposed) safeUnlisten(stop);
    else unlisten = stop;
  }, logFailure);
  return () => {
    isDisposed = true;
    safeUnlisten(unlisten);
    unlisten = null;
  };
}

/** Shows a message in the main window, from one that is about to close. */
export async function toastInMainWindow(
  id: string,
  message: string,
  tone: ToastTone = 'neutral',
): Promise<void> {
  if (!isTauriRuntime()) return;
  const event: ShellEvent = { type: 'toast', tone, id, message };
  await emitTo('main', TAURI_EVENT_CHANNEL, event);
}

async function checkAndroidPermissionCommand(command: string): Promise<boolean> {
  try {
    const res = await invoke<{ granted?: boolean }>(`plugin:${ANDROID_PLUGIN_NAME}|${command}`);
    return Boolean(res?.granted);
  } catch {
    return false;
  }
}

/**
 * Queries all 4 Android native permissions via `brulion-android`.
 */
export async function getAndroidPermissions(): Promise<AndroidPermissionsState> {
  if (!isTauriRuntime()) {
    return { ...DEFAULT_ANDROID_PERMISSIONS };
  }

  const [allFiles, notifications, exactAlarms, fullScreenIntent] = await Promise.all([
    checkAndroidPermissionCommand('has_all_files_access'),
    checkAndroidPermissionCommand('notification_permission'),
    checkAndroidPermissionCommand('can_schedule_exact'),
    checkAndroidPermissionCommand('can_use_full_screen_intent'),
  ]);

  return {
    allFiles,
    notifications,
    exactAlarms,
    fullScreenIntent,
  };
}

/**
 * Requests one Android permission via `brulion-android`.
 * Returns `boolean` for `notifications` (when Android returns an immediate result),
 * or `null` for settings-intent permissions (`allFiles`, `exactAlarms`, `fullScreenIntent`)
 * and outside Tauri.
 */
export async function requestAndroidPermission(
  kind: AndroidPermissionKind,
): Promise<boolean | null> {
  if (!isTauriRuntime()) {
    return null;
  }

  try {
    switch (kind) {
      case 'allFiles': {
        await invoke<null>(`plugin:${ANDROID_PLUGIN_NAME}|request_all_files_access`);
        return null;
      }
      case 'notifications': {
        const res = await invoke<{ granted?: boolean }>(
          `plugin:${ANDROID_PLUGIN_NAME}|request_notification_permission`,
        );
        return typeof res?.granted === 'boolean' ? res.granted : null;
      }
      case 'exactAlarms': {
        await invoke<null>(`plugin:${ANDROID_PLUGIN_NAME}|request_exact_alarms`);
        return null;
      }
      case 'fullScreenIntent': {
        await invoke<null>(`plugin:${ANDROID_PLUGIN_NAME}|request_full_screen_intent`);
        return null;
      }
    }
  } catch {
    return null;
  }
}

/**
 * Queries Android's `PowerManager.isIgnoringBatteryOptimizations` via `brulion-android`.
 * Returns `true` outside Tauri (neutral default on desktop/browser).
 */
export async function isAndroidIgnoringBatteryOptimizations(): Promise<boolean> {
  if (!isTauriRuntime()) {
    return true;
  }
  return checkAndroidPermissionCommand('is_ignoring_battery_optimizations');
}

/**
 * Opens Android's system battery-optimisation list (`ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS`,
 * with fallback to app details) via `brulion-android`. Requires no extra Android manifest permission.
 */
export async function openAndroidBatteryOptimizationSettings(): Promise<boolean> {
  if (!isTauriRuntime()) {
    return false;
  }
  try {
    await invoke<null>(`plugin:${ANDROID_PLUGIN_NAME}|open_battery_optimization_settings`);
    return true;
  } catch {
    return false;
  }
}

const ANDROID_SOUND_MODES: readonly ReminderSoundMode[] = ['default', 'custom', 'vibrate', 'silent'];

/**
 * The app's reminder settings as the Android side takes them: the snooze length rounded and
 * clamped to 1–120 minutes, the missed toggle, and the two sound modes. A value that is not what
 * it should be is left out, so the phone keeps what it has.
 */
export function androidReminderSettingsFrom(
  settings: Pick<
    AppSettingsSnapshot,
    'snoozeMinutes' | 'notifyMissed' | 'reminderSound' | 'alarmSound'
  >,
): AndroidReminderSettingsInput {
  const out: AndroidReminderSettingsInput = {};
  if (typeof settings.snoozeMinutes === 'number' && Number.isFinite(settings.snoozeMinutes)) {
    out.snoozeMinutes = Math.min(120, Math.max(1, Math.round(settings.snoozeMinutes)));
  }
  if (typeof settings.notifyMissed === 'boolean') {
    out.notifyMissed = settings.notifyMissed;
  }
  const reminderMode = settings.reminderSound?.mode;
  if (ANDROID_SOUND_MODES.includes(reminderMode)) {
    out.reminderSound = reminderMode;
  }
  const alarmMode = settings.alarmSound?.mode;
  if (ANDROID_SOUND_MODES.includes(alarmMode)) {
    out.alarmSound = alarmMode;
  }
  return out;
}

/**
 * Replaces the natively scheduled Android reminders/alarms via `brulion-android`. `settings` (the
 * app's reminder settings, `androidReminderSettingsFrom`) go along, so the phone has them before
 * it arms the set.
 */
export async function scheduleAndroidReminders(
  items: AndroidReminderInput[],
  settings?: AndroidReminderSettingsInput,
): Promise<AndroidScheduleResult> {
  if (!isTauriRuntime()) {
    return { scheduled: 0, exact: false };
  }

  try {
    const res = await invoke<{ scheduled?: number; exact?: boolean }>(
      `plugin:${ANDROID_PLUGIN_NAME}|schedule_reminders`,
      settings ? { items, settings } : { items },
    );
    return {
      scheduled: typeof res?.scheduled === 'number' ? res.scheduled : 0,
      exact: Boolean(res?.exact),
    };
  } catch {
    return { scheduled: 0, exact: false };
  }
}

/**
 * Reads and clears any pending Android notification activation that launched the app.
 */
export async function takeAndroidActivation(): Promise<AndroidActivation | null> {
  if (!isTauriRuntime()) {
    return null;
  }

  try {
    const res = await invoke<{ path?: string; line?: number }>(
      `plugin:${ANDROID_PLUGIN_NAME}|take_activation`,
    );
    const path = typeof res?.path === 'string' ? res.path.trim() : '';
    if (!path) {
      return null;
    }
    return {
      path,
      line: typeof res?.line === 'number' && Number.isFinite(res.line) ? res.line : undefined,
    };
  } catch {
    return null;
  }
}

/**
 * Synchronizes Android edge-to-edge status/navigation bar icon contrast and WebView background
 * with Brulion's active dark (`Nocny 2`) or light (`Papier 2`) theme. No-op outside Tauri.
 */
export async function setAndroidSystemBars(light: boolean, background?: string): Promise<void> {
  if (!isTauriRuntime()) {
    return;
  }
  try {
    await invoke<null>(`plugin:${ANDROID_PLUGIN_NAME}|set_system_bars`, {
      light,
      ...(background ? { background } : {}),
    });
  } catch {
    // Desktop / test mocks without the Android plugin ignore safely.
  }
}

/**
 * Enables or disables native Android `OnBackPressedCallback` interception so system Back
 * closes in-app overlays/history when `enabled` is true and falls through to native
 * predictive-back exit on the root screen when `enabled` is false. No-op outside Tauri.
 */
export async function setAndroidBackHandlerEnabled(enabled: boolean): Promise<void> {
  if (!isTauriRuntime()) {
    return;
  }
  try {
    await invoke<null>(`plugin:${ANDROID_PLUGIN_NAME}|set_back_handler_enabled`, {
      enabled,
    });
  } catch {
    // Desktop / test mocks without the Android plugin ignore safely.
  }
}

/**
 * Subscribes to live Android `notification-activated` plugin events with race-safe cleanup.
 */
export function subscribeAndroidActivation(
  onActivate: (activation: AndroidActivation) => void,
): () => void {
  if (!isTauriRuntime()) {
    return () => {};
  }

  let disposed = false;
  let listener: PluginListener | null = null;

  void addPluginListener<{ path?: string; line?: number }>(
    ANDROID_PLUGIN_NAME,
    ANDROID_ACTIVATION_EVENT,
    (payload) => {
      if (disposed) {
        return;
      }
      const path = typeof payload?.path === 'string' ? payload.path.trim() : '';
      if (!path) {
        return;
      }
      onActivate({
        path,
        line:
          typeof payload?.line === 'number' && Number.isFinite(payload.line)
            ? payload.line
            : undefined,
      });
    },
  )
    .then((handle) => {
      if (disposed) {
        safeUnregister(handle);
        return;
      }
      listener = handle;
    })
    .catch(() => {
      // Ignore listener setup errors outside a Tauri runtime.
    });

  return () => {
    disposed = true;
    const current = listener;
    listener = null;
    safeUnregister(current);
  };
}

function hashStringToInt32(value: string): number {
  let hash = 0x811c9dc5;
  for (let i = 0; i < value.length; i += 1) {
    hash ^= value.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193);
  }
  return hash | 0;
}

function parseLocalDateTimeMs(date: string, time: string): number | null {
  const dateMatch = /^(\d{4})-(\d{2})-(\d{2})$/.exec(date.trim());
  const timeMatch = /^(\d{1,2}):(\d{2})(?::\d{2})?$/.exec(time.trim());
  if (!dateMatch || !timeMatch) {
    return null;
  }

  const year = Number(dateMatch[1]);
  const month = Number(dateMatch[2]);
  const day = Number(dateMatch[3]);
  const hours = Number(timeMatch[1]);
  const minutes = Number(timeMatch[2]);

  if (month < 1 || month > 12 || day < 1 || day > 31 || hours < 0 || hours > 23 || minutes < 0 || minutes > 59) {
    return null;
  }

  const dt = new Date(year, month - 1, day, hours, minutes, 0, 0);
  if (
    dt.getFullYear() !== year ||
    dt.getMonth() !== month - 1 ||
    dt.getDate() !== day ||
    dt.getHours() !== hours ||
    dt.getMinutes() !== minutes
  ) {
    return null;
  }

  const ms = dt.getTime();
  return Number.isFinite(ms) ? ms : null;
}

/**
 * Pure helper converting upcoming calendar reminders/alarms into `brulion-android`
 * `AndroidReminder` payloads with deterministic signed 32-bit IDs.
 */
export function buildAndroidRemindersFromCalendar(
  items: CalendarItem[],
  nowMs: number = Date.now(),
  ringMinutes?: number,
): AndroidReminderInput[] {
  const result: AndroidReminderInput[] = [];
  const clampedRing =
    typeof ringMinutes === 'number' && Number.isFinite(ringMinutes)
      ? Math.min(60, Math.max(1, Math.round(ringMinutes)))
      : undefined;

  for (const item of items) {
    const isReminder =
      item.kind === 'reminder' || item.kind === 'alarm' || Boolean(item.hasReminder);
    if (!isReminder || item.done || !item.time) {
      continue;
    }
    const at = parseLocalDateTimeMs(item.date, item.time);
    if (at === null || at <= nowMs) {
      continue;
    }
    const isAlarm = item.kind === 'alarm' || Boolean(item.isAlarm);
    const stableKey = `${item.pageId ?? ''}|${item.date}|${item.time}|${item.title}`;
    const lineZeroBased =
      typeof item.line === 'number' && Number.isFinite(item.line) && item.line > 0
        ? Math.floor(item.line) - 1
        : 0;
    result.push({
      id: hashStringToInt32(stableKey),
      title: item.title,
      body: '',
      at,
      alarm: isAlarm,
      path: item.pageId ?? '',
      line: lineZeroBased,
      ...(isAlarm && clampedRing !== undefined ? { ringMinutes: clampedRing } : {}),
    });
  }

  return result;
}

function isAndroidReminderInput(value: unknown): value is AndroidReminderInput {
  if (!value || typeof value !== 'object') {
    return false;
  }
  const r = value as Partial<AndroidReminderInput>;
  return (
    typeof r.id === 'number' &&
    Number.isInteger(r.id) &&
    typeof r.at === 'number' &&
    Number.isFinite(r.at) &&
    typeof r.title === 'string' &&
    typeof r.body === 'string' &&
    typeof r.alarm === 'boolean' &&
    typeof r.path === 'string' &&
    typeof r.line === 'number' &&
    (r.ringMinutes === undefined || typeof r.ringMinutes === 'number')
  );
}

/**
 * The alarms (`VALARM`) of the open notebook's cached CalDAV calendars and subscriptions, as the
 * native shell reads them for the Android scheduler (`reminders_android_caldav_alarms`): the next
 * 90 days, none while reminders are off or a calendar's own alarms are. Empty outside Tauri and
 * when the shell cannot answer — the notes' reminders are scheduled either way.
 */
export async function fetchAndroidCaldavAlarms(): Promise<AndroidReminderInput[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  try {
    const raw = await invoke<unknown>('reminders_android_caldav_alarms');
    return Array.isArray(raw) ? raw.filter(isAndroidReminderInput) : [];
  } catch {
    return [];
  }
}

/**
 * `base` (the notes' reminders) followed by `extra` (the calendars' alarms). The native scheduler
 * keeps one reminder per id, so an `extra` whose id is taken gets the next free int32 instead of
 * replacing a reminder.
 */
export function mergeAndroidReminders(
  base: AndroidReminderInput[],
  extra: AndroidReminderInput[],
): AndroidReminderInput[] {
  if (extra.length === 0) {
    return base;
  }
  const used = new Set(base.map((r) => r.id));
  const out = [...base];
  for (const item of extra) {
    let id = item.id | 0;
    while (used.has(id)) {
      id = (id + 1) | 0;
    }
    used.add(id);
    out.push(id === item.id ? item : { ...item, id });
  }
  return out;
}

function isSyncProviderKind(value: unknown): value is SyncProviderKind {
  return value === 'local' || value === 'nextcloud' || value === 'webdav' || value === 'folder';
}

function normalizeSyncConfig(raw: Partial<SyncConfigDto> | null | undefined): SyncConfigDto {
  return {
    provider: isSyncProviderKind(raw?.provider) ? raw.provider : 'local',
    serverUrl: typeof raw?.serverUrl === 'string' ? raw.serverUrl : '',
    remoteFolder: typeof raw?.remoteFolder === 'string' ? raw.remoteFolder : '',
    username: typeof raw?.username === 'string' ? raw.username : '',
    hasPassword: Boolean(raw?.hasPassword),
    localFolder: typeof raw?.localFolder === 'string' ? raw.localFolder : '',
    e2eEnabled: Boolean(raw?.e2eEnabled),
    hasE2ePassphrase: Boolean(raw?.hasE2ePassphrase),
    syncIntervalMinutes:
      typeof raw?.syncIntervalMinutes === 'number' && Number.isFinite(raw.syncIntervalMinutes)
        ? Math.max(0, Math.floor(raw.syncIntervalMinutes))
        : 0,
  };
}

function extractNativeErrorMessage(err: unknown): string {
  if (typeof err === 'string' && err.trim().length > 0) {
    return err.trim();
  }
  if (err && typeof err === 'object' && 'message' in err) {
    const msg = (err as { message?: unknown }).message;
    if (typeof msg === 'string' && msg.trim().length > 0) {
      return msg.trim();
    }
  }
  return 'Unknown sync error';
}

/**
 * Loads the persisted native sync configuration (`sync_get_config`).
 * Never receives or exposes a plaintext password (`hasPassword` boolean only).
 */
export async function getSyncConfig(): Promise<SyncConfigDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).getBrowserSyncConfig();
    }
    return { ...DEFAULT_SYNC_CONFIG };
  }

  try {
    const res = await invoke<Partial<SyncConfigDto>>('sync_get_config');
    return normalizeSyncConfig(res);
  } catch {
    return { ...DEFAULT_SYNC_CONFIG };
  }
}

/**
 * Validates and persists native sync configuration (`sync_save_config`).
 * Throws when the Tauri host rejects an invalid URL or folder path.
 */
export async function saveSyncConfig(payload: SaveSyncConfigPayload): Promise<SyncConfigDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).saveBrowserSyncConfig(payload);
    }
    return {
      provider: payload.provider,
      serverUrl: payload.serverUrl.trim(),
      remoteFolder: payload.remoteFolder.trim(),
      username: payload.username.trim(),
      hasPassword: payload.clearPassword
        ? false
        : typeof payload.password === 'string' && payload.password.length > 0,
      localFolder: payload.localFolder.trim(),
      e2eEnabled: Boolean(payload.e2eEnabled),
      hasE2ePassphrase: payload.clearE2ePassphrase
        ? false
        : typeof payload.e2ePassphrase === 'string' && payload.e2ePassphrase.length > 0,
      syncIntervalMinutes:
        typeof payload.syncIntervalMinutes === 'number' && Number.isFinite(payload.syncIntervalMinutes)
          ? Math.max(0, Math.floor(payload.syncIntervalMinutes))
          : 0,
    };
  }

  const res = await invoke<Partial<SyncConfigDto>>('sync_save_config', { config: payload });
  return normalizeSyncConfig(res);
}

/**
 * Tests Nextcloud/WebDAV or local folder sync connectivity (`sync_test_connection`).
 * Accepts an optional draft payload to test unsaved form edits before saving.
 */
export async function testSyncConnection(
  payload?: SaveSyncConfigPayload,
): Promise<SyncTestResult> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserTestSyncConnection(payload);
    }
    return {
      ok: false,
      message: 'Native sync is available only in the desktop or Android app.',
    };
  }

  try {
    const res = await invoke<Partial<SyncTestResult>>(
      'sync_test_connection',
      payload ? { config: payload } : {},
    );
    return {
      ok: Boolean(res?.ok),
      message: typeof res?.message === 'string' ? res.message : '',
      resolvedUrl: typeof res?.resolvedUrl === 'string' ? res.resolvedUrl : undefined,
    };
  } catch (err) {
    return {
      ok: false,
      message: extractNativeErrorMessage(err),
    };
  }
}

function normalizeSyncRunResult(res: Partial<SyncRunResult> | null | undefined): SyncRunResult {
  const recoveryKey =
    typeof res?.recoveryKey === 'string' && res.recoveryKey.trim().length > 0
      ? res.recoveryKey.trim()
      : undefined;
  const pendingDeletions: SyncDeletionItemDto[] = Array.isArray(res?.pendingDeletions)
    ? res.pendingDeletions
        .filter((item): item is SyncDeletionItemDto => Boolean(item && typeof item.path === 'string'))
        .map((item) => ({
          path: item.path,
          direction: item.direction === 'remote' ? 'remote' : 'local',
        }))
    : [];
  const skippedPaths = Array.isArray(res?.skippedPaths)
    ? res.skippedPaths.filter((p): p is string => typeof p === 'string')
    : undefined;
  const skipped =
    typeof res?.skipped === 'number' ? res.skipped : skippedPaths ? skippedPaths.length : undefined;
  return {
    ok: Boolean(res?.ok),
    state: res?.state ?? 'offline',
    provider: typeof res?.provider === 'string' ? res.provider : 'Local',
    lastSyncedAt: typeof res?.lastSyncedAt === 'string' ? res.lastSyncedAt : '—',
    uploaded: typeof res?.uploaded === 'number' ? res.uploaded : 0,
    downloaded: typeof res?.downloaded === 'number' ? res.downloaded : 0,
    deleted: typeof res?.deleted === 'number' ? res.deleted : 0,
    merged: typeof res?.merged === 'number' ? res.merged : 0,
    conflicts: typeof res?.conflicts === 'number' ? res.conflicts : 0,
    message: typeof res?.message === 'string' ? res.message : '',
    ...(typeof res?.error === 'string' ? { error: res.error } : {}),
    encrypted: Boolean(res?.encrypted),
    ...(recoveryKey ? { recoveryKey } : {}),
    needsConfirmation: Boolean(res?.needsConfirmation),
    pendingDeletions,
    ...(typeof skipped === 'number' ? { skipped } : {}),
    ...(skippedPaths ? { skippedPaths } : {}),
  };
}

/**
 * Runs a real `brulion-sync` synchronization pass against the active vault (`sync_run_now`).
 */
export async function runNativeSync(): Promise<SyncRunResult> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return normalizeSyncRunResult(await (await loadBrowserParity()).browserRunWebdavSync());
    }
    return {
      ok: true,
      state: 'local',
      provider: 'Local',
      lastSyncedAt: '—',
      uploaded: 0,
      downloaded: 0,
      deleted: 0,
      merged: 0,
      conflicts: 0,
      message: '',
      encrypted: false,
      needsConfirmation: false,
      pendingDeletions: [],
    };
  }

  const res = await invoke<Partial<SyncRunResult>>('sync_run_now');
  return normalizeSyncRunResult(res);
}

/**
 * Requests cooperative cancellation of an active native sync pass (`sync_cancel`).
 */
export async function syncCancel(): Promise<boolean> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserCancelWebdavSync();
    }
    return false;
  }
  try {
    return Boolean(await invoke<boolean>('sync_cancel'));
  } catch {
    return false;
  }
}

/**
 * Returns pending deletions held back by the mass-deletion safety guard (`sync_get_pending_deletions`).
 */
export async function syncGetPendingDeletions(): Promise<SyncDeletionItemDto[]> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserGetPendingSyncDeletions();
    }
    return [];
  }
  try {
    const raw = await invoke<SyncDeletionItemDto[]>('sync_get_pending_deletions');
    if (!Array.isArray(raw)) return [];
    return raw
      .filter((item): item is SyncDeletionItemDto => Boolean(item && typeof item.path === 'string'))
      .map((item) => ({
        path: item.path,
        direction: item.direction === 'remote' ? 'remote' : 'local',
      }));
  } catch {
    return [];
  }
}

/**
 * Resolves a paused mass-deletion guard (`'allow' | 'keep' | 'cancel'`). `expected` is the list
 * the user approved: `'allow'` deletes nothing unless a fresh pass would delete exactly it
 * (omitted: the list held back by the last run).
 */
export async function syncResolveDeletionGuard(
  decision: 'allow' | 'keep' | 'cancel',
  expected?: SyncDeletionItemDto[],
): Promise<SyncRunResult> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return normalizeSyncRunResult(
        await (
          await loadBrowserParity()
        ).browserResolveSyncDeletionGuard(decision, undefined, expected),
      );
    }
    return {
      ok: true,
      state: 'local',
      provider: 'Local',
      lastSyncedAt: '—',
      uploaded: 0,
      downloaded: 0,
      deleted: 0,
      merged: 0,
      conflicts: 0,
      message: '',
      encrypted: false,
      needsConfirmation: false,
      pendingDeletions: [],
    };
  }
  const res = await invoke<Partial<SyncRunResult>>('sync_resolve_deletion_guard', {
    decision,
    expected,
  });
  return normalizeSyncRunResult(res);
}

/**
 * Loads recent recorded native sync runs (`sync_get_history`).
 */
export async function syncGetHistory(limit = 50): Promise<SyncHistoryRunDto[]> {
  if (!isTauriRuntime()) return [];
  try {
    const raw = await invoke<SyncHistoryRunDto[]>('sync_get_history', { limit });
    return Array.isArray(raw) ? raw : [];
  } catch {
    return [];
  }
}

/**
 * Clears recorded sync history for the active vault (`sync_clear_history`).
 */
export async function syncClearHistory(): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  try {
    return Boolean(await invoke<boolean>('sync_clear_history'));
  } catch {
    return false;
  }
}

/**
 * Queries the active OS credential storage backend (`sync_keychain_status`).
 */
export async function syncKeychainStatus(): Promise<KeychainStatusDto> {
  if (!isTauriRuntime()) {
    return { ...DEFAULT_KEYCHAIN_STATUS };
  }
  try {
    const raw = await invoke<Partial<KeychainStatusDto>>('sync_keychain_status');
    return {
      backend: typeof raw?.backend === 'string' ? raw.backend : 'file-0600',
      available: Boolean(raw?.available),
      storedKeys: typeof raw?.storedKeys === 'number' ? raw.storedKeys : 0,
    };
  } catch {
    return { ...DEFAULT_KEYCHAIN_STATUS };
  }
}

/**
 * Subscribes to live native sync progress events (`brulion:sync-progress`).
 */
export function subscribeSyncProgress(
  onProgress: (progress: SyncProgressDto) => void,
): () => void {
  if (!isTauriRuntime()) {
    return () => {};
  }
  let disposed = false;
  let unlisten: UnlistenFn | null = null;
  void listen<Partial<SyncProgressDto>>(SYNC_PROGRESS_EVENT, (event) => {
    if (disposed || !event.payload) return;
    const p = event.payload;
    onProgress({
      running: Boolean(p.running),
      phase: typeof p.phase === 'string' ? p.phase : '',
      done: typeof p.done === 'number' ? p.done : 0,
      total: typeof p.total === 'number' ? p.total : 0,
      path: typeof p.path === 'string' ? p.path : '',
      bytesDone: typeof p.bytesDone === 'number' ? p.bytesDone : 0,
      changes: typeof p.changes === 'number' ? p.changes : 0,
      errors: typeof p.errors === 'number' ? p.errors : 0,
      elapsedMs: typeof p.elapsedMs === 'number' ? p.elapsedMs : 0,
    });
  })
    .then((fn) => {
      if (disposed) {
        safeUnlisten(fn);
      } else {
        unlisten = fn;
      }
    })
    .catch(() => {
      // Ignore listener setup errors when Tauri event bridge is torn down in tests
    });
  return () => {
    disposed = true;
    const current = unlisten;
    unlisten = null;
    safeUnlisten(current);
  };
}

/**
 * Reveals a backup `.zip` file or the backups folder in the host OS file manager / share sheet (`backup_reveal_file`).
 */
export async function backupRevealFile(backupName?: string): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  try {
    return Boolean(
      await invoke<boolean>('backup_reveal_file', backupName ? { backupName } : {}),
    );
  } catch {
    return false;
  }
}

function isAiProviderKind(value: unknown): value is AiProviderKind {
  return value === 'none' || value === 'local' || value === 'anthropic' || value === 'openai';
}

function normalizeAiConfig(raw: Partial<AiConfigDto> | null | undefined): AiConfigDto {
  const provider: AiProviderKind = isAiProviderKind(raw?.provider) ? raw.provider : 'none';
  const model = typeof raw?.model === 'string' ? raw.model : '';
  const localModelId = typeof raw?.localModelId === 'string' ? raw.localModelId : '';
  const effectiveModel =
    typeof raw?.effectiveModel === 'string'
      ? raw.effectiveModel
      : provider === 'none'
        ? ''
        : provider === 'local'
          ? localModelId
          : model;
  return {
    provider,
    baseUrl: typeof raw?.baseUrl === 'string' ? raw.baseUrl : '',
    model,
    hasApiKey: Boolean(raw?.hasApiKey),
    systemPrompt: typeof raw?.systemPrompt === 'string' ? raw.systemPrompt : '',
    effectiveModel,
    ...(localModelId ? { localModelId } : {}),
    ...(typeof raw?.localProjectorPath === 'string' && raw.localProjectorPath.length > 0
      ? { localProjectorPath: raw.localProjectorPath }
      : {}),
    ...(typeof raw?.localContextTokens === 'number' && raw.localContextTokens > 0
      ? { localContextTokens: raw.localContextTokens }
      : {}),
    ...(typeof raw?.localThreads === 'number' && raw.localThreads > 0
      ? { localThreads: raw.localThreads }
      : {}),
    ...(typeof raw?.localRuntimePath === 'string' && raw.localRuntimePath.length > 0
      ? { localRuntimePath: raw.localRuntimePath }
      : {}),
  };
}

function extractAiErrorMessage(err: unknown): string {
  if (typeof err === 'string' && err.trim().length > 0) {
    return err.trim();
  }
  if (err && typeof err === 'object' && 'message' in err) {
    const msg = (err as { message?: unknown }).message;
    if (typeof msg === 'string' && msg.trim().length > 0) {
      return msg.trim();
    }
  }
  return 'Unknown AI provider error';
}

/**
 * Loads the persisted native AI provider configuration (`ai_get_config`).
 * Never receives or exposes a plaintext API key (`hasApiKey` boolean only).
 */
export async function getAiConfig(): Promise<AiConfigDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).getBrowserAiConfig();
    }
    return { ...DEFAULT_AI_CONFIG };
  }

  const res = await invoke<Partial<AiConfigDto>>('ai_get_config');
  return normalizeAiConfig(res);
}

/**
 * Validates and persists native AI provider configuration (`ai_save_config`).
 * Throws when the Tauri host rejects an invalid base URL.
 */
export async function saveAiConfig(payload: SaveAiConfigPayload): Promise<AiConfigDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).saveBrowserAiConfig(payload);
    }
    const trimmedModel = payload.model.trim();
    const localModelId = payload.localModelId?.trim() ?? '';
    return {
      provider: payload.provider,
      baseUrl: payload.baseUrl.trim().replace(/\/+$/, ''),
      model: trimmedModel,
      hasApiKey: payload.clearApiKey
        ? false
        : typeof payload.apiKey === 'string' && payload.apiKey.trim().length > 0,
      systemPrompt: payload.systemPrompt.trim(),
      effectiveModel:
        payload.provider === 'none'
          ? ''
          : payload.provider === 'local'
            ? localModelId
            : trimmedModel,
      ...(localModelId ? { localModelId } : {}),
      ...(payload.localProjectorPath?.trim()
        ? { localProjectorPath: payload.localProjectorPath.trim() }
        : {}),
      ...(typeof payload.localContextTokens === 'number' && payload.localContextTokens > 0
        ? { localContextTokens: payload.localContextTokens }
        : {}),
      ...(typeof payload.localThreads === 'number' && payload.localThreads > 0
        ? { localThreads: payload.localThreads }
        : {}),
      ...(payload.localRuntimePath?.trim()
        ? { localRuntimePath: payload.localRuntimePath.trim() }
        : {}),
    };
  }

  const res = await invoke<Partial<AiConfigDto>>('ai_save_config', { config: payload });
  return normalizeAiConfig(res);
}

/**
 * Tests connectivity against the configured (or draft) Anthropic or OpenAI-compatible AI endpoint
 * (`ai_test_connection`).
 */
export async function testAiConnection(payload?: SaveAiConfigPayload): Promise<AiTestResult> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserTestAiConnection(payload);
    }
    return {
      ok: false,
      message: 'Native AI providers are available only in the desktop or Android app.',
    };
  }

  try {
    const res = await invoke<Partial<AiTestResult>>(
      'ai_test_connection',
      payload ? { config: payload } : {},
    );
    return {
      ok: Boolean(res?.ok),
      message: typeof res?.message === 'string' ? res.message : '',
      model: typeof res?.model === 'string' && res.model.length > 0 ? res.model : undefined,
    };
  } catch (err) {
    return {
      ok: false,
      message: extractAiErrorMessage(err),
    };
  }
}

/**
 * Sends a conversation turn (with optional active-page context) to the configured native AI
 * provider (`ai_send_message`).
 */
export async function sendNativeAiMessage(args: AiSendArgs): Promise<AiSendResult> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserSendAiMessage(args);
    }
    return {
      ok: false,
      text: '',
      model: '',
      inputTokens: 0,
      outputTokens: 0,
      error: 'Native AI providers are available only in the desktop or Android app.',
    };
  }

  try {
    const res = await invoke<Partial<AiSendResult>>('ai_send_message', { args });
    return {
      ok: Boolean(res?.ok),
      text: typeof res?.text === 'string' ? res.text : '',
      model: typeof res?.model === 'string' ? res.model : '',
      inputTokens: typeof res?.inputTokens === 'number' ? res.inputTokens : 0,
      outputTokens: typeof res?.outputTokens === 'number' ? res.outputTokens : 0,
      error: typeof res?.error === 'string' && res.error.length > 0 ? res.error : undefined,
    };
  } catch (err) {
    return {
      ok: false,
      text: '',
      model: '',
      inputTokens: 0,
      outputTokens: 0,
      error: extractAiErrorMessage(err),
    };
  }
}

/**
 * Lists all real `brulion-io` importers (19 formats) and exporters (12 formats) from Tauri
 * (`io_list_capabilities`). Returns empty lists outside a Tauri runtime.
 */
export async function ioListCapabilities(): Promise<IoCapabilitiesDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserListIoCapabilities();
    }
    return { importers: [], exporters: [] };
  }

  try {
    const res = await invoke<Partial<IoCapabilitiesDto>>('io_list_capabilities');
    const importers: ImporterCapabilityDto[] = Array.isArray(res?.importers)
      ? res.importers
          .filter((item): item is ImporterCapabilityDto => Boolean(item && typeof item.id === 'string'))
          .map((item) => ({
            id: item.id,
            name: typeof item.name === 'string' ? item.name : item.id,
            description: typeof item.description === 'string' ? item.description : '',
            extensions: Array.isArray(item.extensions)
              ? item.extensions.filter((e): e is string => typeof e === 'string')
              : [],
            acceptsDirectory: Boolean(item.acceptsDirectory),
            acceptsFile: item.acceptsFile !== false,
          }))
      : [];
    const exporters: ExporterCapabilityDto[] = Array.isArray(res?.exporters)
      ? res.exporters
          .filter((item): item is ExporterCapabilityDto => Boolean(item && typeof item.id === 'string'))
          .map((item) => ({
            id: item.id,
            name: typeof item.name === 'string' ? item.name : item.id,
            description: typeof item.description === 'string' ? item.description : '',
            defaultExtension: typeof item.defaultExtension === 'string' ? item.defaultExtension : '',
            producesDirectory: Boolean(item.producesDirectory),
          }))
      : [];
    return { importers, exporters };
  } catch {
    return { importers: [], exporters: [] };
  }
}

/**
 * Runs a real `brulion-io` import into the active vault (`io_run_import`).
 */
export async function ioRunImport(request: ImportRunRequest): Promise<ImportRunResult> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserRunImport(request);
    }
    throw new Error('Native import is available only in the desktop or Android app.');
  }

  const res = await invoke<Partial<ImportRunResult>>('io_run_import', { request });
  return {
    importerId: typeof res?.importerId === 'string' ? res.importerId : request.importerId,
    ...(res?.dryRun !== undefined ? { dryRun: Boolean(res.dryRun) } : {}),
    importedPages: typeof res?.importedPages === 'number' ? res.importedPages : 0,
    importedAssets: typeof res?.importedAssets === 'number' ? res.importedAssets : 0,
    skipped: typeof res?.skipped === 'number' ? res.skipped : 0,
    ...(Array.isArray(res?.samplePaths)
      ? { samplePaths: res.samplePaths.filter((p): p is string => typeof p === 'string') }
      : {}),
    warnings: Array.isArray(res?.warnings)
      ? res.warnings.filter((w): w is string => typeof w === 'string')
      : [],
    targetFolder: typeof res?.targetFolder === 'string' ? res.targetFolder : '',
  };
}

/**
 * Analyzes a CSV/TSV file or folder on OS disk (`io_analyze_csv_file`).
 */
export async function ioAnalyzeCsvFile(
  request: AnalyzeCsvFileRequest,
): Promise<IoCsvAnalysisResult> {
  if (!isTauriRuntime()) {
    throw new Error('Disk CSV analysis is available only in the desktop or Android app.');
  }
  const res = await invoke<Partial<IoCsvAnalysisResult>>('io_analyze_csv_file', { request });
  return {
    files: Array.isArray(res?.files) ? res.files : [],
    warnings: Array.isArray(res?.warnings)
      ? res.warnings.filter((w): w is string => typeof w === 'string')
      : [],
  };
}

/**
 * Runs a real `brulion-io` export from the active vault to disk (`io_run_export`).
 */
export async function ioRunExport(request: ExportRunRequest): Promise<ExportRunResult> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserRunExport(request);
    }
    throw new Error('Native export is available only in the desktop or Android app.');
  }

  const res = await invoke<Partial<ExportRunResult>>('io_run_export', { request });
  return {
    exporterId: typeof res?.exporterId === 'string' ? res.exporterId : request.exporterId,
    filesWritten: typeof res?.filesWritten === 'number' ? res.filesWritten : 0,
    totalBytes: typeof res?.totalBytes === 'number' ? res.totalBytes : 0,
    outputPath: typeof res?.outputPath === 'string' ? res.outputPath : request.destinationPath,
    warnings: Array.isArray(res?.warnings)
      ? res.warnings.filter((w): w is string => typeof w === 'string')
      : [],
  };
}

/**
 * Runs a dry-run static site publish preview via `brulion-publish` (`publish_preview`).
 */
export async function publishPreview(request: PublishRequest): Promise<PublishPreviewResult> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserPublishPreview(request);
    }
    throw new Error('Static site publishing is available only in the desktop or Android app.');
  }

  const res = await invoke<Partial<PublishPreviewResult>>('publish_preview', { request });
  return {
    pageCount: typeof res?.pageCount === 'number' ? res.pageCount : 0,
    assetCount: typeof res?.assetCount === 'number' ? res.assetCount : 0,
    totalBytes: typeof res?.totalBytes === 'number' ? res.totalBytes : 0,
    excludedCount: typeof res?.excludedCount === 'number' ? res.excludedCount : 0,
    samplePaths: Array.isArray(res?.samplePaths)
      ? res.samplePaths.filter((p): p is string => typeof p === 'string')
      : [],
  };
}

/**
 * Publishes a static HTML site (optionally password-protected with PBKDF2 + AES-256-GCM `BRL1`)
 * to a local folder (`publish_to_folder`).
 */
export async function publishToFolder(request: PublishFolderRequest): Promise<PublishFolderResult> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserPublishStaticSite(request);
    }
    throw new Error('Static site publishing is available only in the desktop or Android app.');
  }

  const res = await invoke<Partial<PublishFolderResult>>('publish_to_folder', { request });
  return {
    filesWritten: typeof res?.filesWritten === 'number' ? res.filesWritten : 0,
    totalBytes: typeof res?.totalBytes === 'number' ? res.totalBytes : 0,
    protected: Boolean(res?.protected),
    outputPath: typeof res?.outputPath === 'string' ? res.outputPath : request.destinationDir,
    indexPath: typeof res?.indexPath === 'string' ? res.indexPath : '',
    excludedCount: typeof res?.excludedCount === 'number' ? res.excludedCount : 0,
  };
}

// ---------------------------------------------------------------------------
// Wave 11A: GitHub / GitLab / Codeberg (Forgejo), CalDAV & Syncthing bridges
// ---------------------------------------------------------------------------

function isGitHostKind(value: unknown): value is GitHostKind {
  return value === 'github' || value === 'gitlab' || value === 'forgejo';
}

function normalizeGitHubConfig(raw: Partial<GitHubConfigDto> | null | undefined): GitHubConfigDto {
  return {
    hostKind: isGitHostKind(raw?.hostKind) ? raw.hostKind : 'github',
    apiBaseUrl: typeof raw?.apiBaseUrl === 'string' ? raw.apiBaseUrl : '',
    owner: typeof raw?.owner === 'string' ? raw.owner : '',
    repo: typeof raw?.repo === 'string' ? raw.repo : '',
    branch: typeof raw?.branch === 'string' ? raw.branch : '',
    subdir: typeof raw?.subdir === 'string' ? raw.subdir : '',
    hasToken: Boolean(raw?.hasToken),
    autoPullOnOpen: Boolean(raw?.autoPullOnOpen),
    commitAuthorName: typeof raw?.commitAuthorName === 'string' ? raw.commitAuthorName : '',
    commitAuthorEmail: typeof raw?.commitAuthorEmail === 'string' ? raw.commitAuthorEmail : '',
    lastSyncedAt: typeof raw?.lastSyncedAt === 'string' ? raw.lastSyncedAt : '',
    lastCommitSha: typeof raw?.lastCommitSha === 'string' ? raw.lastCommitSha : '',
  };
}

export async function githubGetConfig(): Promise<GitHubConfigDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).getBrowserGithubConfig();
    }
    return { ...DEFAULT_GITHUB_CONFIG };
  }
  try {
    const res = await invoke<Partial<GitHubConfigDto>>('github_get_config');
    return normalizeGitHubConfig(res);
  } catch {
    return { ...DEFAULT_GITHUB_CONFIG };
  }
}

export async function githubSaveConfig(payload: SaveGitHubConfigPayload): Promise<GitHubConfigDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).saveBrowserGithubConfig(payload);
    }
    return {
      hostKind: payload.hostKind,
      apiBaseUrl: payload.apiBaseUrl.trim().replace(/\/+$/, ''),
      owner: payload.owner.trim(),
      repo: payload.repo.trim(),
      branch: payload.branch.trim(),
      subdir: payload.subdir.trim(),
      hasToken: payload.clearToken
        ? false
        : typeof payload.token === 'string' && payload.token.trim().length > 0,
      autoPullOnOpen: Boolean(payload.autoPullOnOpen),
      commitAuthorName: (payload.commitAuthorName ?? '').trim(),
      commitAuthorEmail: (payload.commitAuthorEmail ?? '').trim(),
      lastSyncedAt: '',
      lastCommitSha: '',
    };
  }
  const res = await invoke<Partial<GitHubConfigDto>>('github_save_config', { config: payload });
  return normalizeGitHubConfig(res);
}

export async function githubTestConnection(
  payload?: SaveGitHubConfigPayload,
): Promise<GitHubTestResult> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserTestGithubConnection(payload);
    }
    return {
      ok: false,
      message: 'Git repository sync is available only in the desktop or Android app.',
      defaultBranch: '',
      headSha: '',
    };
  }
  try {
    const res = await invoke<Partial<GitHubTestResult>>(
      'github_test_connection',
      payload ? { config: payload } : {},
    );
    return {
      ok: Boolean(res?.ok),
      message: typeof res?.message === 'string' ? res.message : '',
      defaultBranch: typeof res?.defaultBranch === 'string' ? res.defaultBranch : '',
      headSha: typeof res?.headSha === 'string' ? res.headSha : '',
    };
  } catch (err) {
    return {
      ok: false,
      message: extractNativeErrorMessage(err),
      defaultBranch: '',
      headSha: '',
    };
  }
}

export async function githubSyncNow(
  mode: GitHubSyncMode,
  commitMessage?: string,
): Promise<GitHubSyncResult> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      pulledFiles: 0,
      pushedFiles: 0,
      headSha: '',
      conflicts: [],
      message: 'Git repository sync is available only in the desktop or Android app.',
    };
  }
  const args: { mode: GitHubSyncMode; commitMessage?: string } = { mode };
  if (typeof commitMessage === 'string' && commitMessage.trim().length > 0) {
    args.commitMessage = commitMessage.trim();
  }
  const res = await invoke<Partial<GitHubSyncResult>>('github_sync_now', args);
  return {
    ok: Boolean(res?.ok),
    pulledFiles: typeof res?.pulledFiles === 'number' ? res.pulledFiles : 0,
    pushedFiles: typeof res?.pushedFiles === 'number' ? res.pushedFiles : 0,
    headSha: typeof res?.headSha === 'string' ? res.headSha : '',
    conflicts: Array.isArray(res?.conflicts)
      ? res.conflicts.filter((c): c is string => typeof c === 'string')
      : [],
    message: typeof res?.message === 'string' ? res.message : '',
    ...(typeof res?.proposalUrl === 'string' && res.proposalUrl.trim().length > 0
      ? { proposalUrl: res.proposalUrl.trim() }
      : {}),
  };
}

/**
 * Lists uncommitted local changes for a GitHub/GitLab/Forgejo linked vault (`github_local_changes`).
 */
export async function githubLocalChanges(): Promise<GitHubLocalChangesDto> {
  if (!isTauriRuntime()) {
    return { hasPulled: false, headCommit: '', changes: [] };
  }
  try {
    const raw = await invoke<Partial<GitHubLocalChangesDto>>('github_local_changes');
    const changes: GitHubLocalChangeDto[] = Array.isArray(raw?.changes)
      ? raw.changes
          .filter((c): c is GitHubLocalChangeDto => Boolean(c && typeof c.path === 'string'))
          .map((c) => ({
            path: c.path,
            kind: c.kind === 'added' || c.kind === 'deleted' ? c.kind : 'modified',
            proposed: Boolean(c.proposed),
            diffPreview: typeof c.diffPreview === 'string' ? c.diffPreview : '',
          }))
      : [];
    return {
      hasPulled: Boolean(raw?.hasPulled),
      headCommit: typeof raw?.headCommit === 'string' ? raw.headCommit : '',
      changes,
    };
  } catch {
    return { hasPulled: false, headCommit: '', changes: [] };
  }
}

/**
 * Commits selected local changes directly or proposes a Pull/Merge Request (`github_commit_changes`).
 */
export async function githubCommitChanges(
  payload: GitHubCommitPayload,
): Promise<GitHubSyncResult> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      pulledFiles: 0,
      pushedFiles: 0,
      headSha: '',
      conflicts: [],
      message: 'Git repository sync is available only in the desktop or Android app.',
    };
  }
  const res = await invoke<Partial<GitHubSyncResult>>('github_commit_changes', { args: payload });
  return {
    ok: Boolean(res?.ok),
    pulledFiles: typeof res?.pulledFiles === 'number' ? res.pulledFiles : 0,
    pushedFiles: typeof res?.pushedFiles === 'number' ? res.pushedFiles : 0,
    headSha: typeof res?.headSha === 'string' ? res.headSha : '',
    conflicts: Array.isArray(res?.conflicts)
      ? res.conflicts.filter((c): c is string => typeof c === 'string')
      : [],
    message: typeof res?.message === 'string' ? res.message : '',
    ...(typeof res?.proposalUrl === 'string' && res.proposalUrl.trim().length > 0
      ? { proposalUrl: res.proposalUrl.trim() }
      : {}),
  };
}

/**
 * Clones a GitHub/GitLab/Forgejo repository into a local folder (`github_clone_as_vault`). The caller
 * opens it as a notebook, with the store's `openVault`.
 */
export async function githubCloneAsVault(payload: GitHubClonePayload): Promise<GitHubCloneResult> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      vaultPath: '',
      pulledFiles: 0,
      headSha: '',
      message: 'Git repository cloning is available only in the desktop or Android app.',
    };
  }
  const res = await invoke<Partial<GitHubCloneResult>>('github_clone_as_vault', { args: payload });
  return {
    ok: Boolean(res?.ok),
    vaultPath: typeof res?.vaultPath === 'string' ? res.vaultPath : '',
    pulledFiles: typeof res?.pulledFiles === 'number' ? res.pulledFiles : 0,
    headSha: typeof res?.headSha === 'string' ? res.headSha : '',
    message: typeof res?.message === 'string' ? res.message : '',
  };
}

function normalizeCalDavAccount(
  raw: Partial<CalDavAccountDto> | null | undefined,
): CalDavAccountDto {
  return {
    id: typeof raw?.id === 'string' ? raw.id : '',
    label: typeof raw?.label === 'string' ? raw.label : '',
    enabled: raw?.enabled !== false,
    serverUrl: typeof raw?.serverUrl === 'string' ? raw.serverUrl : '',
    username: typeof raw?.username === 'string' ? raw.username : '',
    hasPassword: Boolean(raw?.hasPassword),
    emailAddresses: Array.isArray(raw?.emailAddresses)
      ? raw.emailAddresses.filter((u): u is string => typeof u === 'string')
      : [],
    calendarUrl: typeof raw?.calendarUrl === 'string' ? raw.calendarUrl : '',
    calendarName: typeof raw?.calendarName === 'string' ? raw.calendarName : '',
    taskListUrl: typeof raw?.taskListUrl === 'string' ? raw.taskListUrl : '',
    syncTasksBidirectional: Boolean(raw?.syncTasksBidirectional),
    alarmsEnabled: raw?.alarmsEnabled !== false,
  };
}

function normalizeCalDavConfig(raw: Partial<CalDavConfigDto> | null | undefined): CalDavConfigDto {
  return {
    enabled: Boolean(raw?.enabled),
    serverUrl: typeof raw?.serverUrl === 'string' ? raw.serverUrl : '',
    username: typeof raw?.username === 'string' ? raw.username : '',
    hasPassword: Boolean(raw?.hasPassword),
    emailAddresses: Array.isArray(raw?.emailAddresses)
      ? raw.emailAddresses.filter((u): u is string => typeof u === 'string')
      : [],
    calendarUrl: typeof raw?.calendarUrl === 'string' ? raw.calendarUrl : '',
    taskListUrl: typeof raw?.taskListUrl === 'string' ? raw.taskListUrl : '',
    icsFeedUrls: Array.isArray(raw?.icsFeedUrls)
      ? raw.icsFeedUrls.filter((u): u is string => typeof u === 'string')
      : [],
    syncTasksBidirectional: Boolean(raw?.syncTasksBidirectional),
    alarmsEnabled: raw?.alarmsEnabled !== false,
    extraAccounts: Array.isArray(raw?.extraAccounts)
      ? raw.extraAccounts.map((a) => normalizeCalDavAccount(a))
      : [],
    lastSyncedAt: typeof raw?.lastSyncedAt === 'string' ? raw.lastSyncedAt : '',
  };
}

export async function caldavGetConfig(): Promise<CalDavConfigDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).getBrowserCaldavConfig();
    }
    return { ...DEFAULT_CALDAV_CONFIG, emailAddresses: [], icsFeedUrls: [], extraAccounts: [] };
  }
  try {
    const res = await invoke<Partial<CalDavConfigDto>>('caldav_get_config');
    return normalizeCalDavConfig(res);
  } catch {
    return { ...DEFAULT_CALDAV_CONFIG, emailAddresses: [], icsFeedUrls: [], extraAccounts: [] };
  }
}

export async function caldavSaveConfig(payload: SaveCalDavConfigPayload): Promise<CalDavConfigDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).saveBrowserCaldavConfig(payload);
    }
    return {
      enabled: Boolean(payload.enabled),
      serverUrl: payload.serverUrl.trim(),
      username: payload.username.trim(),
      hasPassword: payload.clearPassword
        ? false
        : typeof payload.password === 'string' && payload.password.length > 0,
      emailAddresses: (payload.emailAddresses ?? []).map((e) => e.trim()).filter(Boolean),
      calendarUrl: payload.calendarUrl.trim(),
      taskListUrl: payload.taskListUrl.trim(),
      icsFeedUrls: payload.icsFeedUrls.map((u) => u.trim()).filter((u) => u.length > 0),
      syncTasksBidirectional: Boolean(payload.syncTasksBidirectional),
      alarmsEnabled: payload.alarmsEnabled !== false,
      extraAccounts: (payload.extraAccounts ?? []).map((acct, idx) => ({
        id: acct.id?.trim() || `acct-${idx + 1}`,
        label: acct.label.trim(),
        enabled: acct.enabled !== false,
        serverUrl: acct.serverUrl.trim(),
        username: acct.username.trim(),
        hasPassword: acct.clearPassword
          ? false
          : typeof acct.password === 'string' && acct.password.length > 0,
        emailAddresses: (acct.emailAddresses ?? []).map((e) => e.trim()).filter(Boolean),
        calendarUrl: acct.calendarUrl.trim(),
        calendarName: (acct.calendarName ?? '').trim(),
        taskListUrl: acct.taskListUrl.trim(),
        syncTasksBidirectional: Boolean(acct.syncTasksBidirectional),
        alarmsEnabled: acct.alarmsEnabled !== false,
      })),
      lastSyncedAt: '',
    };
  }
  const res = await invoke<Partial<CalDavConfigDto>>('caldav_save_config', { config: payload });
  return normalizeCalDavConfig(res);
}

export async function caldavTestConnection(
  payload?: SaveCalDavConfigPayload,
): Promise<CalDavTestResult> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserTestCaldavConnection(payload);
    }
    return {
      ok: false,
      message: 'CalDAV calendar discovery is available only in the desktop or Android app.',
      calendars: [],
    };
  }
  try {
    const res = await invoke<Partial<CalDavTestResult>>(
      'caldav_test_connection',
      payload ? { config: payload } : {},
    );
    const calendars: CalDavDiscoveredCalendar[] = Array.isArray(res?.calendars)
      ? res.calendars
          .filter((c): c is CalDavDiscoveredCalendar => Boolean(c && typeof c.url === 'string'))
          .map((c) => ({
            url: c.url,
            displayName: typeof c.displayName === 'string' ? c.displayName : c.url,
            supportsEvents: Boolean(c.supportsEvents),
            supportsTasks: Boolean(c.supportsTasks),
          }))
      : [];
    return {
      ok: Boolean(res?.ok),
      message: typeof res?.message === 'string' ? res.message : '',
      calendars,
    };
  } catch (err) {
    return {
      ok: false,
      message: extractNativeErrorMessage(err),
      calendars: [],
    };
  }
}

export async function caldavSyncNow(): Promise<CalDavSyncResult> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      eventsSynced: 0,
      tasksPulled: 0,
      tasksPushed: 0,
      tasksSynced: false,
      failedSources: 0,
      message: 'CalDAV synchronization is available only in the desktop or Android app.',
    };
  }
  const res = await invoke<Partial<CalDavSyncResult>>('caldav_sync_now');
  return {
    ok: Boolean(res?.ok),
    eventsSynced: typeof res?.eventsSynced === 'number' ? res.eventsSynced : 0,
    tasksPulled: typeof res?.tasksPulled === 'number' ? res.tasksPulled : 0,
    tasksPushed: typeof res?.tasksPushed === 'number' ? res.tasksPushed : 0,
    // A native side from before `tasksSynced` sent the counts only: tasks moved if any count is not 0.
    tasksSynced:
      typeof res?.tasksSynced === 'boolean'
        ? res.tasksSynced
        : (res?.tasksPulled ?? 0) > 0 || (res?.tasksPushed ?? 0) > 0,
    failedSources: typeof res?.failedSources === 'number' ? res.failedSources : 0,
    message: typeof res?.message === 'string' ? res.message : '',
  };
}

function normalizeParticipationStatus(raw: unknown): CalendarParticipationStatus {
  switch (raw) {
    case 'accepted':
    case 'tentative':
    case 'declined':
    case 'delegated':
      return raw;
    default:
      return 'needsAction';
  }
}

function normalizeParticipant(raw: unknown): CalendarParticipantDto | undefined {
  if (!raw || typeof raw !== 'object') return undefined;
  const p = raw as Partial<CalendarParticipantDto>;
  if (typeof p.address !== 'string' || p.address.length === 0) return undefined;
  return {
    address: p.address,
    name: typeof p.name === 'string' ? p.name : '',
    status: normalizeParticipationStatus(p.status),
    role: typeof p.role === 'string' ? p.role : 'REQ-PARTICIPANT',
  };
}

export async function caldavListEvents(
  fromDate: string,
  toDate: string,
): Promise<CalDavEventListResult> {
  if (!isTauriRuntime()) {
    return { events: [], calendars: [] };
  }
  try {
    const res = await invoke<Partial<CalDavEventListResult>>('caldav_list_events', {
      fromDate,
      toDate,
    });
    const events: ExternalCalendarEventDto[] = Array.isArray(res?.events)
      ? res.events
          .filter(
            (ev): ev is ExternalCalendarEventDto =>
              Boolean(ev && typeof ev.id === 'string' && typeof ev.date === 'string'),
          )
          .map((ev) => {
            const organizer = normalizeParticipant(ev.organizer);
            const attendees = Array.isArray(ev.attendees)
              ? ev.attendees
                  .map((a) => normalizeParticipant(a))
                  .filter((a): a is CalendarParticipantDto => Boolean(a))
              : [];
            return {
              id: ev.id,
              title: typeof ev.title === 'string' ? ev.title : '',
              date: ev.date,
              ...(typeof ev.startTime === 'string' && ev.startTime.length > 0
                ? { startTime: ev.startTime }
                : {}),
              ...(typeof ev.endTime === 'string' && ev.endTime.length > 0
                ? { endTime: ev.endTime }
                : {}),
              allDay: Boolean(ev.allDay),
              calendarName: typeof ev.calendarName === 'string' ? ev.calendarName : '',
              location: typeof ev.location === 'string' ? ev.location : '',
              description: typeof ev.description === 'string' ? ev.description : '',
              ...(typeof ev.calendarId === 'string' && ev.calendarId.length > 0
                ? { calendarId: ev.calendarId }
                : {}),
              ...(typeof ev.uid === 'string' && ev.uid.length > 0 ? { uid: ev.uid } : {}),
              ...(typeof ev.instance === 'string' && ev.instance.length > 0
                ? { instance: ev.instance }
                : {}),
              ...(typeof ev.endDate === 'string' && ev.endDate.length > 0
                ? { endDate: ev.endDate }
                : {}),
              readOnly: Boolean(ev.readOnly),
              recurring: Boolean(ev.recurring),
              recurrenceRule: typeof ev.recurrenceRule === 'string' ? ev.recurrenceRule : '',
              ...(typeof ev.reminderMinutes === 'number'
                ? { reminderMinutes: ev.reminderMinutes }
                : {}),
              color: typeof ev.color === 'string' ? ev.color : '',
              ...(organizer ? { organizer } : {}),
              attendees,
              ...(typeof ev.myStatus === 'string'
                ? { myStatus: normalizeParticipationStatus(ev.myStatus) }
                : {}),
              isOrganizer: Boolean(ev.isOrganizer),
            };
          })
      : [];
    const calendars: CalDavCalendarSummaryDto[] = Array.isArray(res?.calendars)
      ? res.calendars
          .filter(
            (c): c is CalDavCalendarSummaryDto =>
              Boolean(c && typeof c.id === 'string' && c.id.length > 0),
          )
          .map((c) => ({
            id: c.id,
            name: typeof c.name === 'string' ? c.name : c.id,
            accountId: typeof c.accountId === 'string' ? c.accountId : '',
            accountLabel: typeof c.accountLabel === 'string' ? c.accountLabel : '',
            readOnly: Boolean(c.readOnly),
            showEvents: c.showEvents !== false,
            alarms: c.alarms !== false,
            color: typeof c.color === 'string' ? c.color : '',
          }))
      : [];
    return { events, calendars };
  } catch {
    return { events: [], calendars: [] };
  }
}

function normalizeMutationResult(
  raw: Partial<CalDavEventMutationResult> | null | undefined,
  fallbackCalendarId: string,
  fallbackUid = '',
): CalDavEventMutationResult {
  return {
    ok: Boolean(raw?.ok),
    synced: Boolean(raw?.synced),
    uid: typeof raw?.uid === 'string' ? raw.uid : fallbackUid,
    calendarId: typeof raw?.calendarId === 'string' ? raw.calendarId : fallbackCalendarId,
    message: typeof raw?.message === 'string' ? raw.message : '',
  };
}

export async function caldavCreateEvent(
  payload: CalDavCreateEventPayload,
): Promise<CalDavEventMutationResult> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      synced: false,
      uid: '',
      calendarId: payload.calendarId,
      message: 'CalDAV events are available only in the desktop or Android app.',
    };
  }
  const res = await invoke<Partial<CalDavEventMutationResult>>('caldav_create_event', {
    event: payload,
  });
  return normalizeMutationResult(res, payload.calendarId);
}

export async function caldavUpdateEvent(
  payload: CalDavUpdateEventPayload,
): Promise<CalDavEventMutationResult> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      synced: false,
      uid: payload.uid,
      calendarId: payload.calendarId,
      message: 'CalDAV events are available only in the desktop or Android app.',
    };
  }
  const res = await invoke<Partial<CalDavEventMutationResult>>('caldav_update_event', {
    event: payload,
  });
  return normalizeMutationResult(res, payload.calendarId, payload.uid);
}

export async function caldavDeleteEvent(
  payload: CalDavDeleteEventPayload,
): Promise<CalDavEventMutationResult> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      synced: false,
      uid: payload.uid,
      calendarId: payload.calendarId,
      message: 'CalDAV events are available only in the desktop or Android app.',
    };
  }
  const res = await invoke<Partial<CalDavEventMutationResult>>('caldav_delete_event', {
    event: payload,
  });
  return normalizeMutationResult(res, payload.calendarId, payload.uid);
}

export async function caldavRsvpEvent(
  payload: CalDavRsvpEventPayload,
): Promise<CalDavEventMutationResult> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      synced: false,
      uid: payload.uid,
      calendarId: payload.calendarId,
      message: 'CalDAV invitations are available only in the desktop or Android app.',
    };
  }
  const res = await invoke<Partial<CalDavEventMutationResult>>('caldav_rsvp_event', {
    rsvp: payload,
  });
  return normalizeMutationResult(res, payload.calendarId, payload.uid);
}

function normalizeSyncthingConfig(
  raw: Partial<SyncthingConfigDto> | null | undefined,
): SyncthingConfigDto {
  const apiUrl =
    typeof raw?.apiUrl === 'string' && raw.apiUrl.trim().length > 0
      ? raw.apiUrl
      : DEFAULT_SYNCTHING_CONFIG.apiUrl;
  return {
    apiUrl,
    folderId: typeof raw?.folderId === 'string' ? raw.folderId : '',
    hasApiKey: Boolean(raw?.hasApiKey),
    hasStignore: Boolean(raw?.hasStignore),
  };
}

export async function syncthingGetConfig(): Promise<SyncthingConfigDto> {
  if (!isTauriRuntime()) {
    return { ...DEFAULT_SYNCTHING_CONFIG };
  }
  try {
    const res = await invoke<Partial<SyncthingConfigDto>>('syncthing_get_config');
    return normalizeSyncthingConfig(res);
  } catch {
    return { ...DEFAULT_SYNCTHING_CONFIG };
  }
}

export async function syncthingSaveConfig(
  payload: SaveSyncthingConfigPayload,
): Promise<SyncthingConfigDto> {
  if (!isTauriRuntime()) {
    const trimmedUrl = payload.apiUrl.trim().replace(/\/+$/, '');
    return {
      apiUrl: trimmedUrl.length > 0 ? trimmedUrl : DEFAULT_SYNCTHING_CONFIG.apiUrl,
      folderId: payload.folderId.trim(),
      hasApiKey: payload.clearApiKey
        ? false
        : typeof payload.apiKey === 'string' && payload.apiKey.trim().length > 0,
      hasStignore: false,
    };
  }
  const res = await invoke<Partial<SyncthingConfigDto>>('syncthing_save_config', {
    config: payload,
  });
  return normalizeSyncthingConfig(res);
}

export async function syncthingStatus(
  payload?: SaveSyncthingConfigPayload,
): Promise<SyncthingStatusDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      state: 'offline',
      folderId: '',
      folderLabel: '',
      completionPercent: 0,
      needFiles: 0,
      globalFiles: 0,
      needBytes: 0,
      globalBytes: 0,
      connectedDevices: 0,
      errors: 0,
      message: 'Syncthing status helper is available only in the desktop or Android app.',
    };
  }
  try {
    const res = await invoke<Partial<SyncthingStatusDto>>(
      'syncthing_status',
      payload ? { config: payload } : {},
    );
    return {
      ok: Boolean(res?.ok),
      state: typeof res?.state === 'string' ? res.state : 'offline',
      folderId: typeof res?.folderId === 'string' ? res.folderId : '',
      folderLabel: typeof res?.folderLabel === 'string' ? res.folderLabel : '',
      completionPercent: typeof res?.completionPercent === 'number' ? res.completionPercent : 0,
      needFiles: typeof res?.needFiles === 'number' ? res.needFiles : 0,
      globalFiles: typeof res?.globalFiles === 'number' ? res.globalFiles : 0,
      needBytes: typeof res?.needBytes === 'number' ? res.needBytes : 0,
      globalBytes: typeof res?.globalBytes === 'number' ? res.globalBytes : 0,
      connectedDevices: typeof res?.connectedDevices === 'number' ? res.connectedDevices : 0,
      errors: typeof res?.errors === 'number' ? res.errors : 0,
      message: typeof res?.message === 'string' ? res.message : '',
    };
  } catch (err) {
    return {
      ok: false,
      state: 'offline',
      folderId: '',
      folderLabel: '',
      completionPercent: 0,
      needFiles: 0,
      globalFiles: 0,
      needBytes: 0,
      globalBytes: 0,
      connectedDevices: 0,
      errors: 0,
      message: extractNativeErrorMessage(err),
    };
  }
}

export async function syncthingWriteStignore(
  overwrite = false,
): Promise<SyncthingStignoreResult> {
  if (!isTauriRuntime()) {
    throw new Error('Generating .stignore is available only in the desktop or Android app.');
  }
  const res = await invoke<Partial<SyncthingStignoreResult>>('syncthing_write_stignore', {
    overwrite,
  });
  return {
    written: Boolean(res?.written),
    path: typeof res?.path === 'string' ? res.path : '',
    alreadyExisted: Boolean(res?.alreadyExisted),
  };
}

// ---------------------------------------------------------------------------
// Wave 11B: Scheduled AI Conversations & Webhook Automation bridges
// ---------------------------------------------------------------------------

function isScheduleCadenceKind(value: unknown): value is ScheduleCadenceKind {
  return value === 'daily' || value === 'weekly' || value === 'monthly' || value === 'interval';
}

function isAutomationTargetMode(value: unknown): value is AutomationTargetMode {
  return value === 'journal' || value === 'page';
}

function normalizeScheduleRule(raw: Partial<ScheduleRuleDto> | null | undefined): ScheduleRuleDto {
  return {
    id: typeof raw?.id === 'string' ? raw.id : '',
    name: typeof raw?.name === 'string' ? raw.name : '',
    enabled: raw?.enabled !== false,
    prompt: typeof raw?.prompt === 'string' ? raw.prompt : '',
    kind: isScheduleCadenceKind(raw?.kind) ? raw.kind : 'daily',
    hour: typeof raw?.hour === 'number' ? raw.hour : 9,
    minute: typeof raw?.minute === 'number' ? raw.minute : 0,
    weekday: typeof raw?.weekday === 'number' ? raw.weekday : 1,
    dayOfMonth: typeof raw?.dayOfMonth === 'number' ? raw.dayOfMonth : 1,
    intervalMinutes: typeof raw?.intervalMinutes === 'number' ? raw.intervalMinutes : 60,
    targetMode: isAutomationTargetMode(raw?.targetMode) ? raw.targetMode : 'journal',
    targetPageTitle: typeof raw?.targetPageTitle === 'string' ? raw.targetPageTitle : '',
    nextRunAt: typeof raw?.nextRunAt === 'string' ? raw.nextRunAt : '',
    isDue: Boolean(raw?.isDue),
    lastRunAt: typeof raw?.lastRunAt === 'string' ? raw.lastRunAt : '',
    lastStatus: typeof raw?.lastStatus === 'string' ? raw.lastStatus : '',
    lastError: typeof raw?.lastError === 'string' ? raw.lastError : '',
  };
}

function normalizeWebhookRule(
  raw: Partial<WebhookRuleDto> | null | undefined,
  port: number,
): WebhookRuleDto {
  const maskedToken = typeof raw?.maskedToken === 'string' ? raw.maskedToken : '…';
  return {
    id: typeof raw?.id === 'string' ? raw.id : '',
    name: typeof raw?.name === 'string' ? raw.name : '',
    enabled: raw?.enabled !== false,
    maskedToken,
    endpointPreview:
      typeof raw?.endpointPreview === 'string' && raw.endpointPreview.length > 0
        ? raw.endpointPreview
        : `http://127.0.0.1:${port}/hooks/${maskedToken}`,
    prompt: typeof raw?.prompt === 'string' ? raw.prompt : '',
    targetMode: isAutomationTargetMode(raw?.targetMode) ? raw.targetMode : 'journal',
    targetPageTitle: typeof raw?.targetPageTitle === 'string' ? raw.targetPageTitle : '',
    minIntervalSeconds: typeof raw?.minIntervalSeconds === 'number' ? raw.minIntervalSeconds : 60,
    lastTriggeredAt: typeof raw?.lastTriggeredAt === 'string' ? raw.lastTriggeredAt : '',
    triggerCount: typeof raw?.triggerCount === 'number' ? raw.triggerCount : 0,
    lastStatus: typeof raw?.lastStatus === 'string' ? raw.lastStatus : '',
  };
}

function normalizeWebhookList(raw: Partial<WebhookListDto> | null | undefined): WebhookListDto {
  const listenPort =
    typeof raw?.listenPort === 'number' && raw.listenPort > 0
      ? raw.listenPort
      : DEFAULT_WEBHOOK_PORT;
  const hooks = Array.isArray(raw?.hooks)
    ? raw.hooks
        .filter((h): h is WebhookRuleDto => Boolean(h && typeof h.id === 'string'))
        .map((h) => normalizeWebhookRule(h, listenPort))
    : [];
  return {
    listenerEnabled: Boolean(raw?.listenerEnabled),
    listenerRunning: Boolean(raw?.listenerRunning),
    listenPort,
    baseUrl:
      typeof raw?.baseUrl === 'string' && raw.baseUrl.length > 0
        ? raw.baseUrl
        : `http://127.0.0.1:${listenPort}`,
    hooks,
  };
}

export async function scheduleList(): Promise<ScheduleListDto> {
  if (!isTauriRuntime()) {
    return { rules: [], dueCount: 0 };
  }
  try {
    const res = await invoke<Partial<ScheduleListDto>>('schedule_list');
    const rules = Array.isArray(res?.rules)
      ? res.rules
          .filter((r): r is ScheduleRuleDto => Boolean(r && typeof r.id === 'string'))
          .map(normalizeScheduleRule)
      : [];
    const dueCount =
      typeof res?.dueCount === 'number'
        ? res.dueCount
        : rules.filter((r) => r.isDue).length;
    return { rules, dueCount };
  } catch {
    return { rules: [], dueCount: 0 };
  }
}

export async function scheduleSave(rule: ScheduleRuleInput): Promise<ScheduleRuleDto> {
  if (!isTauriRuntime()) {
    throw new Error('Scheduled AI conversations are available only in the desktop or Android app.');
  }
  const res = await invoke<Partial<ScheduleRuleDto>>('schedule_save', { rule });
  return normalizeScheduleRule(res);
}

export async function scheduleDelete(id: string): Promise<AutomationOkDto> {
  if (!isTauriRuntime()) {
    return { ok: false };
  }
  const res = await invoke<Partial<AutomationOkDto>>('schedule_delete', { id });
  return { ok: Boolean(res?.ok) };
}

export async function scheduleRunNow(id: string): Promise<ScheduleRunResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      outputPagePath: '',
      replyPreview: '',
      message: 'Scheduled AI conversations are available only in the desktop or Android app.',
    };
  }
  try {
    const res = await invoke<Partial<ScheduleRunResultDto>>('schedule_run_now', { id });
    return {
      ok: Boolean(res?.ok),
      outputPagePath: typeof res?.outputPagePath === 'string' ? res.outputPagePath : '',
      replyPreview: typeof res?.replyPreview === 'string' ? res.replyPreview : '',
      message: typeof res?.message === 'string' ? res.message : '',
    };
  } catch (err) {
    return {
      ok: false,
      outputPagePath: '',
      replyPreview: '',
      message: extractNativeErrorMessage(err),
    };
  }
}

export async function scheduleCheckDue(): Promise<ScheduleDueResultDto> {
  if (!isTauriRuntime()) {
    return { dueIds: [], rules: [] };
  }
  try {
    const res = await invoke<Partial<ScheduleDueResultDto>>('schedule_check_due');
    const rules = Array.isArray(res?.rules)
      ? res.rules
          .filter((r): r is ScheduleRuleDto => Boolean(r && typeof r.id === 'string'))
          .map(normalizeScheduleRule)
      : [];
    const dueIds = Array.isArray(res?.dueIds)
      ? res.dueIds.filter((id): id is string => typeof id === 'string')
      : rules.filter((r) => r.isDue).map((r) => r.id);
    return { dueIds, rules };
  } catch {
    return { dueIds: [], rules: [] };
  }
}

export async function webhookList(): Promise<WebhookListDto> {
  if (!isTauriRuntime()) {
    return { ...DEFAULT_WEBHOOK_LIST, hooks: [] };
  }
  try {
    const res = await invoke<Partial<WebhookListDto>>('webhook_list');
    return normalizeWebhookList(res);
  } catch {
    return { ...DEFAULT_WEBHOOK_LIST, hooks: [] };
  }
}

export async function webhookSave(input: WebhookRuleInput): Promise<WebhookSaveResultDto> {
  if (!isTauriRuntime()) {
    throw new Error('Webhook automation is available only in the desktop or Android app.');
  }
  const res = await invoke<Partial<WebhookSaveResultDto>>('webhook_save', { input });
  const portMatch =
    typeof res?.endpointUrl === 'string' ? /:(\d+)\/hooks\//.exec(res.endpointUrl) : null;
  const port = portMatch ? Number(portMatch[1]) : DEFAULT_WEBHOOK_PORT;
  return {
    rule: normalizeWebhookRule(res?.rule, port),
    ...(typeof res?.createdToken === 'string' && res.createdToken.length > 0
      ? { createdToken: res.createdToken }
      : {}),
    ...(typeof res?.endpointUrl === 'string' && res.endpointUrl.length > 0
      ? { endpointUrl: res.endpointUrl }
      : {}),
  };
}

export async function webhookDelete(id: string): Promise<AutomationOkDto> {
  if (!isTauriRuntime()) {
    return { ok: false };
  }
  const res = await invoke<Partial<AutomationOkDto>>('webhook_delete', { id });
  return { ok: Boolean(res?.ok) };
}

export async function webhookSetListener(
  enabled: boolean,
  port: number,
): Promise<WebhookListDto> {
  if (!isTauriRuntime()) {
    throw new Error('Webhook listener is available only in the desktop or Android app.');
  }
  const res = await invoke<Partial<WebhookListDto>>('webhook_set_listener', { enabled, port });
  return normalizeWebhookList(res);
}

export async function webhookTestTrigger(
  id: string,
  payload: string,
  contentType?: string,
): Promise<WebhookTriggerResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      statusCode: 0,
      outputPagePath: '',
      bodyKind: '',
      preview: '',
      message: 'Webhook automation is available only in the desktop or Android app.',
    };
  }
  try {
    const args: { id: string; payload: string; contentType?: string } = { id, payload };
    if (typeof contentType === 'string' && contentType.trim().length > 0) {
      args.contentType = contentType.trim();
    }
    const res = await invoke<Partial<WebhookTriggerResultDto>>('webhook_test_trigger', args);
    return {
      ok: Boolean(res?.ok),
      statusCode: typeof res?.statusCode === 'number' ? res.statusCode : 0,
      outputPagePath: typeof res?.outputPagePath === 'string' ? res.outputPagePath : '',
      bodyKind: typeof res?.bodyKind === 'string' ? res.bodyKind : '',
      preview: typeof res?.preview === 'string' ? res.preview : '',
      message: typeof res?.message === 'string' ? res.message : '',
    };
  } catch (err) {
    return {
      ok: false,
      statusCode: 500,
      outputPagePath: '',
      bodyKind: '',
      preview: '',
      message: extractNativeErrorMessage(err),
    };
  }
}

// ---------------------------------------------------------------------------
// Wave 10: Live Sandboxed Luau Extensions VM, ViewTree & Exercise Catalog
// ---------------------------------------------------------------------------

const EXT_VM_DESKTOP_ONLY_MSG =
  'Live Luau Extensions VM runs in the native Desktop or Android Tauri app.';

function normalizeExtViewResult(
  raw: Partial<ExtViewResultDto> | null | undefined,
  fallbackExtId: string,
  fallbackViewId: string,
): ExtViewResultDto {
  const root: ExtNodeDto =
    raw?.root && typeof raw.root === 'object' && typeof raw.root.type === 'string'
      ? raw.root
      : { type: 'stack', children: [] };
  return {
    extensionId: typeof raw?.extensionId === 'string' ? raw.extensionId : fallbackExtId,
    viewId: typeof raw?.viewId === 'string' ? raw.viewId : fallbackViewId,
    title: typeof raw?.title === 'string' ? raw.title : fallbackExtId,
    root,
    logs: Array.isArray(raw?.logs) ? raw.logs.filter((l): l is string => typeof l === 'string') : [],
    elapsedMs: typeof raw?.elapsedMs === 'number' ? raw.elapsedMs : 0,
    ...(raw?.timer && typeof raw.timer === 'object' ? { timer: raw.timer } : {}),
    ...(typeof raw?.error === 'string' && raw.error.length > 0 ? { error: raw.error } : {}),
  };
}

/** The view the main window shows, as extensions hear of it (`brulion.on("route")`). */
export interface WindowRouteDto {
  view: string;
  path?: string;
  date?: string;
  extension?: string;
  name?: string;
}

/**
 * Tells the app's VM whether Restricted Mode is on and, while an extension wants to know, the
 * view on screen. Resolves with whether one does: 0, or a number that asks for the view.
 */
export async function extVmReportWindow(
  restricted: boolean,
  route: WindowRouteDto | null,
): Promise<number> {
  if (!isTauriRuntime()) return 0;
  return invoke<number>('ext_vm_report_window', { restricted, route });
}

/** Hears from the app that an extension wants to know the view on screen, or no longer does. */
export function subscribeViewWanted(onAsked: (asked: number) => void): () => void {
  if (!isTauriRuntime()) return () => {};
  let disposed = false;
  let unlisten: UnlistenFn | null = null;
  listen<number>(VIEW_WANTED_EVENT, (event) => {
    if (!disposed) onAsked(event.payload);
  }).then(
    (fn) => {
      if (disposed) safeUnlisten(fn);
      else unlisten = fn;
    },
    (error: unknown) => {
      void diagLogEvent('app', 'warning', `cannot listen to ${VIEW_WANTED_EVENT}: ${String(error)}`);
    },
  );
  return () => {
    disposed = true;
    safeUnlisten(unlisten);
  };
}

function normalizeExtTimersEvent(
  raw: Partial<ExtTimersEventDto> | null | undefined,
): ExtTimersEventDto {
  const timers = Array.isArray(raw?.timers)
    ? raw.timers.filter(
        (item): item is ExtRunningTimerDto =>
          Boolean(item && typeof item.id === 'string' && typeof item.extensionId === 'string'),
      )
    : [];
  const ended = Array.isArray(raw?.ended)
    ? raw.ended.filter(
        (item): item is ExtTimerEndedDto =>
          Boolean(item && typeof item.id === 'string' && typeof item.extensionId === 'string'),
      )
    : [];
  return ended.length > 0 ? { timers, ended } : { timers };
}

/** Lists all persisted active extension timers from the desktop/Android VM runtime. */
export async function extVmListTimers(): Promise<ExtTimersEventDto> {
  if (!isTauriRuntime()) return { timers: [] };
  const raw = await invoke<Partial<ExtTimersEventDto>>('ext_vm_list_timers');
  return normalizeExtTimersEvent(raw);
}

/** Stops an active extension timer by its UI id (`ext:<extensionId>` or `ext:<extensionId>:<timerId>`). */
export async function extVmStopTimer(id: string): Promise<ExtTimersEventDto> {
  if (!isTauriRuntime()) return { timers: [] };
  const raw = await invoke<Partial<ExtTimersEventDto>>('ext_vm_stop_timer', { id });
  return normalizeExtTimersEvent(raw);
}

/** Subscribes to live extension timer state updates and completions (`brulion://extension-timers`). */
export function subscribeExtensionTimers(
  onUpdate: (event: ExtTimersEventDto) => void,
): () => void {
  if (!isTauriRuntime()) return () => {};
  let disposed = false;
  let unlisten: UnlistenFn | null = null;
  listen<Partial<ExtTimersEventDto>>(EXTENSION_TIMERS_EVENT, (event) => {
    if (!disposed) onUpdate(normalizeExtTimersEvent(event.payload));
  }).then(
    (fn) => {
      if (disposed) safeUnlisten(fn);
      else unlisten = fn;
    },
    (error: unknown) => {
      void diagLogEvent(
        'app',
        'warning',
        `cannot listen to ${EXTENSION_TIMERS_EVENT}: ${String(error)}`,
      );
    },
  );
  return () => {
    disposed = true;
    safeUnlisten(unlisten);
  };
}

/** Subscribes to genuine `brulion.notify` deliveries (`brulion://extension-notify`). */
export function subscribeExtensionNotify(
  onNotify: (event: ExtNotificationEventDto) => void,
): () => void {
  if (!isTauriRuntime()) return () => {};
  let disposed = false;
  let unlisten: UnlistenFn | null = null;
  listen<ExtNotificationEventDto>(EXTENSION_NOTIFY_EVENT, (event) => {
    if (!disposed && event.payload && typeof event.payload.id === 'string') {
      onNotify(event.payload);
    }
  }).then(
    (fn) => {
      if (disposed) safeUnlisten(fn);
      else unlisten = fn;
    },
    (error: unknown) => {
      void diagLogEvent(
        'app',
        'warning',
        `cannot listen to ${EXTENSION_NOTIFY_EVENT}: ${String(error)}`,
      );
    },
  );
  return () => {
    disposed = true;
    safeUnlisten(unlisten);
  };
}

export async function extVmList(locale?: string): Promise<ExtVmListDto> {
  if (!isTauriRuntime()) {
    return { ...DEFAULT_EXT_VM_LIST, extensions: [] };
  }
  try {
    const args: { locale?: string } = {};
    if (typeof locale === 'string' && locale.trim().length > 0) {
      args.locale = locale.trim();
    }
    const res = await invoke<Partial<ExtVmListDto>>('ext_vm_list', args);
    const extensions: ExtensionRuntimeDto[] = Array.isArray(res?.extensions)
      ? res.extensions
          .filter((ext): ext is ExtensionRuntimeDto => Boolean(ext && typeof ext.id === 'string'))
          .map((ext) => ({
            id: ext.id,
            name: typeof ext.name === 'string' ? ext.name : ext.id,
            description: typeof ext.description === 'string' ? ext.description : '',
            builtin: Boolean(ext.builtin),
            enabled: ext.enabled !== false,
            permissions: Array.isArray(ext.permissions)
              ? ext.permissions.filter((p): p is string => typeof p === 'string')
              : [],
            ...(typeof ext.path === 'string' && ext.path.length > 0 ? { path: ext.path } : {}),
            commands: Array.isArray(ext.commands)
              ? ext.commands
                  .filter((c): c is ExtensionCommandRefDto => Boolean(c && typeof c.id === 'string'))
                  .map((c) => ({
                    id: c.id,
                    label: typeof c.label === 'string' && c.label.length > 0 ? c.label : c.id,
                  }))
              : [],
            views: Array.isArray(ext.views)
              ? ext.views
                  .filter((v): v is ExtensionViewRefDto => Boolean(v && typeof v.id === 'string'))
                  .map((v) => ({
                    id: v.id,
                    title: typeof v.title === 'string' && v.title.length > 0 ? v.title : v.id,
                  }))
              : [],
            errors: Array.isArray(ext.errors)
              ? ext.errors.filter((e): e is string => typeof e === 'string')
              : [],
            ...(typeof ext.reactionsStopped === 'string'
              ? { reactionsStopped: ext.reactionsStopped }
              : {}),
            ...(typeof ext.live === 'string' ? { live: ext.live } : {}),
          }))
      : [];
    return {
      available: res?.available !== false,
      vmVersion: typeof res?.vmVersion === 'string' ? res.vmVersion : '',
      extensions,
      activeVaultPath: typeof res?.activeVaultPath === 'string' ? res.activeVaultPath : null,
    };
  } catch {
    return { ...DEFAULT_EXT_VM_LIST, extensions: [] };
  }
}

export async function extVmRenderView(options: ExtVmRenderViewOptions): Promise<ExtViewResultDto> {
  if (!isTauriRuntime()) {
    return {
      extensionId: options.extensionId,
      viewId: options.viewId ?? '',
      title: options.extensionId,
      root: { type: 'empty', title: options.extensionId, text: EXT_VM_DESKTOP_ONLY_MSG, icon: '' },
      logs: [],
      elapsedMs: 0,
      error: EXT_VM_DESKTOP_ONLY_MSG,
    };
  }
  try {
    const args: Record<string, unknown> = { extensionId: options.extensionId };
    if (options.viewId) args.viewId = options.viewId;
    if (options.locale) args.locale = options.locale;
    if (options.theme) args.theme = options.theme;
    if (options.params) args.params = options.params;
    const res = await invoke<Partial<ExtViewResultDto>>('ext_vm_render_view', args);
    return normalizeExtViewResult(res, options.extensionId, options.viewId ?? '');
  } catch (err) {
    const message = extractNativeErrorMessage(err);
    return {
      extensionId: options.extensionId,
      viewId: options.viewId ?? '',
      title: options.extensionId,
      root: { type: 'alert', title: options.extensionId, text: message, tone: 'danger' },
      logs: [],
      elapsedMs: 0,
      error: message,
    };
  }
}

function normalizeExtQuestionField(raw: unknown): ExtensionQuestionFieldDto | null {
  if (!raw || typeof raw !== 'object') return null;
  const obj = raw as Record<string, unknown>;
  const key = typeof obj.key === 'string' ? obj.key : '';
  if (!key) return null;
  const kind = typeof obj.kind === 'string' && obj.kind ? obj.kind : 'text';
  const rawValue = typeof obj.value === 'string' ? obj.value : '';
  const textValue = typeof obj.textValue === 'string' ? obj.textValue : rawValue;
  const parsedNum =
    typeof obj.numberValue === 'number' && Number.isFinite(obj.numberValue)
      ? obj.numberValue
      : rawValue.trim().length > 0 && Number.isFinite(Number(rawValue))
        ? Number(rawValue)
        : typeof obj.min === 'number' && Number.isFinite(obj.min)
          ? obj.min
          : 0;
  return {
    key,
    kind,
    label: typeof obj.label === 'string' && obj.label ? obj.label : key,
    placeholder: typeof obj.placeholder === 'string' ? obj.placeholder : '',
    textValue,
    numberValue: parsedNum,
    step: typeof obj.step === 'number' && Number.isFinite(obj.step) ? obj.step : 1,
    unit: typeof obj.unit === 'string' ? obj.unit : '',
    ...(typeof obj.min === 'number' && Number.isFinite(obj.min) ? { min: obj.min } : {}),
    ...(typeof obj.max === 'number' && Number.isFinite(obj.max) ? { max: obj.max } : {}),
  };
}

function normalizeExtSuspendedQuestion(raw: unknown): ExtSuspendedQuestionDto | undefined {
  if (!raw || typeof raw !== 'object') return undefined;
  const obj = raw as Record<string, unknown>;
  if (typeof obj.serial !== 'number' || !Number.isFinite(obj.serial)) return undefined;
  const kind = typeof obj.kind === 'string' && obj.kind ? obj.kind : 'ask';
  const extensionId = typeof obj.extensionId === 'string' ? obj.extensionId : '';
  const extensionTitle =
    typeof obj.extensionTitle === 'string' && obj.extensionTitle ? obj.extensionTitle : extensionId;
  const title = typeof obj.title === 'string' ? obj.title : '';
  const fields = Array.isArray(obj.fields)
    ? obj.fields
        .map(normalizeExtQuestionField)
        .filter((f): f is ExtensionQuestionFieldDto => f !== null)
    : [];
  const options = Array.isArray(obj.options)
    ? obj.options.filter((o): o is string => typeof o === 'string')
    : [];
  return {
    serial: obj.serial,
    kind,
    extensionId,
    extensionTitle,
    title,
    details: typeof obj.details === 'string' ? obj.details : '',
    placeholder: typeof obj.placeholder === 'string' ? obj.placeholder : '',
    options,
    fields,
    ...(typeof obj.defaultValue === 'string' && obj.defaultValue.length > 0
      ? { defaultValue: obj.defaultValue }
      : {}),
    ...(typeof obj.isWasm === 'boolean' ? { isWasm: obj.isWasm } : {}),
  };
}

export async function extVmDispatchAction(
  options: ExtVmDispatchActionOptions,
): Promise<ExtActionResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      view: normalizeExtViewResult(undefined, options.extensionId, options.viewId ?? ''),
      mutatedPaths: [],
      error: EXT_VM_DESKTOP_ONLY_MSG,
    };
  }
  try {
    const args: Record<string, unknown> = {
      extensionId: options.extensionId,
      actionId: options.actionId,
    };
    if (options.viewId) args.viewId = options.viewId;
    if (options.payload) args.payload = options.payload;
    if (options.formState) args.formState = options.formState;
    const res = await invoke<Partial<ExtActionResultDto>>('ext_vm_dispatch_action', args);
    const question = normalizeExtSuspendedQuestion(res?.question);
    return {
      ok: Boolean(res?.ok),
      view: normalizeExtViewResult(res?.view, options.extensionId, options.viewId ?? ''),
      ...(typeof res?.toast === 'string' && res.toast.length > 0 ? { toast: res.toast } : {}),
      ...(typeof res?.toastTone === 'string' && res.toastTone.length > 0
        ? { toastTone: res.toastTone }
        : {}),
      mutatedPaths: Array.isArray(res?.mutatedPaths)
        ? res.mutatedPaths.filter((p): p is string => typeof p === 'string')
        : [],
      ...(typeof res?.openPage === 'string' && res.openPage.length > 0
        ? { openPage: res.openPage }
        : {}),
      ...(question ? { question } : {}),
      ...(typeof res?.error === 'string' && res.error.length > 0 ? { error: res.error } : {}),
    };
  } catch (err) {
    const message = extractNativeErrorMessage(err);
    return {
      ok: false,
      view: normalizeExtViewResult(undefined, options.extensionId, options.viewId ?? ''),
      mutatedPaths: [],
      error: message,
    };
  }
}

function failedExtCommand(error: string): ExtCommandResultDto {
  return {
    ok: false,
    output: '',
    value: null,
    logs: [],
    mutatedPaths: [],
    elapsedMs: 0,
    error,
  };
}

function normalizeExtCommandResult(
  res: Partial<ExtCommandResultDto> | null | undefined,
): ExtCommandResultDto {
  const question = normalizeExtSuspendedQuestion(res?.question);
  const text = (value: unknown) => (typeof value === 'string' && value.length > 0 ? value : null);
  const toast = text(res?.toast);
  const toastTone = text(res?.toastTone);
  const openPage = text(res?.openPage);
  const error = text(res?.error);
  return {
    ok: Boolean(res?.ok),
    output: typeof res?.output === 'string' ? res.output : '',
    value: res?.value ?? null,
    logs: Array.isArray(res?.logs) ? res.logs.filter((l): l is string => typeof l === 'string') : [],
    ...(toast ? { toast } : {}),
    ...(toastTone ? { toastTone } : {}),
    ...(openPage ? { openPage } : {}),
    mutatedPaths: Array.isArray(res?.mutatedPaths)
      ? res.mutatedPaths.filter((p): p is string => typeof p === 'string')
      : [],
    elapsedMs: typeof res?.elapsedMs === 'number' ? res.elapsedMs : 0,
    ...(question ? { question } : {}),
    ...(error ? { error } : {}),
  };
}

export async function extVmRunCommand(
  options: ExtVmRunCommandOptions,
): Promise<ExtCommandResultDto> {
  if (!isTauriRuntime()) return failedExtCommand(EXT_VM_DESKTOP_ONLY_MSG);
  try {
    const args: Record<string, unknown> = {
      extensionId: options.extensionId,
      commandId: options.commandId,
    };
    if (options.args) args.args = options.args;
    if (options.page) args.page = options.page;
    return normalizeExtCommandResult(
      await invoke<Partial<ExtCommandResultDto>>('ext_vm_run_command', args),
    );
  } catch (err) {
    return failedExtCommand(extractNativeErrorMessage(err));
  }
}

/**
 * Takes an extension loaded for this run of the app (`brulion-cli app load`) out again, by the id
 * of its row in `extVmList`. `false`: there was none.
 */
export async function extVmUnloadLive(id: string): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  try {
    return (await invoke<boolean>('ext_vm_unload_live', { id })) === true;
  } catch (err) {
    throw new Error(extractNativeErrorMessage(err));
  }
}

export async function extVmEvalConsole(
  code: string,
  extensionId?: string,
): Promise<ExtConsoleResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      status: 'unavailable',
      output: '',
      value: null,
      logs: [],
      elapsedMs: 0,
      mutatedPaths: [],
      error: EXT_VM_DESKTOP_ONLY_MSG,
    };
  }
  try {
    const args: Record<string, unknown> = { code };
    if (typeof extensionId === 'string' && extensionId.trim().length > 0) {
      args.extensionId = extensionId.trim();
    }
    const res = await invoke<Partial<ExtConsoleResultDto>>('ext_vm_eval_console', args);
    return {
      ok: Boolean(res?.ok),
      status: typeof res?.status === 'string' ? res.status : res?.ok ? 'ok' : 'error',
      output: typeof res?.output === 'string' ? res.output : '',
      value: res?.value ?? null,
      logs: Array.isArray(res?.logs) ? res.logs.filter((l): l is string => typeof l === 'string') : [],
      elapsedMs: typeof res?.elapsedMs === 'number' ? res.elapsedMs : 0,
      mutatedPaths: Array.isArray(res?.mutatedPaths)
        ? res.mutatedPaths.filter((p): p is string => typeof p === 'string')
        : [],
      ...(typeof res?.error === 'string' && res.error.length > 0 ? { error: res.error } : {}),
    };
  } catch (err) {
    return {
      ok: false,
      status: 'error',
      output: '',
      value: null,
      logs: [],
      elapsedMs: 0,
      mutatedPaths: [],
      error: extractNativeErrorMessage(err),
    };
  }
}

export async function extVmExercisesSearch(
  options?: ExtVmExercisesSearchOptions,
): Promise<ExerciseSearchResultDto> {
  const fallbackLocale = options?.locale ?? 'pl';
  if (!isTauriRuntime()) {
    return { total: 0, locale: fallbackLocale, muscles: [], items: [] };
  }
  try {
    const args: Record<string, unknown> = {};
    if (typeof options?.query === 'string' && options.query.trim().length > 0) {
      args.query = options.query.trim();
    }
    if (typeof options?.muscleGroup === 'string' && options.muscleGroup.trim().length > 0) {
      args.muscleGroup = options.muscleGroup.trim();
    }
    if (typeof options?.locale === 'string' && options.locale.trim().length > 0) {
      args.locale = options.locale.trim();
    }
    if (typeof options?.limit === 'number' && options.limit > 0) {
      args.limit = Math.floor(options.limit);
    }
    const res = await invoke<Partial<ExerciseSearchResultDto>>('ext_vm_exercises_search', args);
    return {
      total: typeof res?.total === 'number' ? res.total : 0,
      locale: typeof res?.locale === 'string' ? res.locale : fallbackLocale,
      muscles: Array.isArray(res?.muscles) ? res.muscles : [],
      items: Array.isArray(res?.items) ? res.items : [],
    };
  } catch {
    return { total: 0, locale: fallbackLocale, muscles: [], items: [] };
  }
}

// Wave 12A: Real Code Mode, Git & Terminal DTOs
export interface CodeOkDto {
  ok: boolean;
}

export interface CodeProjectDto {
  id: string;
  name: string;
  rootPath: string;
  addedAt: string;
  isGitRepo: boolean;
  currentBranch: string;
  dirtyCount: number;
}

export interface GitFileEntryDto {
  path: string;
  oldPath: string;
  status: string;
  letter: string;
  stagedCode: string;
  unstagedCode: string;
}

export interface GitBranchDto {
  name: string;
  current: boolean;
  remote: boolean;
  upstream: string;
  ahead: number;
  behind: number;
  oid: string;
}

export interface GitWorktreeDto {
  path: string;
  branch: string;
  head: string;
  bare: boolean;
  detached: boolean;
  locked: boolean;
}

export interface GitCommitDto {
  oid: string;
  shortOid: string;
  authorName: string;
  authorEmail: string;
  authorTime: number;
  subject: string;
}

export interface GitStatusDto {
  isGitRepo: boolean;
  branch: string;
  detached: boolean;
  initial: boolean;
  upstream: string;
  ahead: number;
  behind: number;
  staged: GitFileEntryDto[];
  unstaged: GitFileEntryDto[];
  untracked: GitFileEntryDto[];
  branches: GitBranchDto[];
  worktrees: GitWorktreeDto[];
  recentCommits: GitCommitDto[];
}

export type GitDiffLineKind = 'add' | 'del' | 'context' | 'meta';

export interface GitDiffLineDto {
  kind: GitDiffLineKind;
  prefix: string;
  text: string;
  oldLine?: number;
  newLine?: number;
}

export interface DiffHunkDto {
  header: string;
  oldStart: number;
  oldLines: number;
  newStart: number;
  newLines: number;
  section: string;
  lines: GitDiffLineDto[];
}

export interface GitDiffDto {
  filePath: string;
  staged: boolean;
  isBinary: boolean;
  hunks: DiffHunkDto[];
  rawDiff: string;
  truncated?: boolean;
}

export interface GitCommitResultDto {
  ok: boolean;
  commitSha: string;
  summary: string;
}

export interface GitBranchSwitchResultDto {
  ok: boolean;
  branch: string;
}

export type GitCheckpointAction = 'create' | 'list' | 'apply';

export interface GitCheckpointDto {
  stashRef: string;
  index: number;
  oid: string;
  time: number;
  branch: string;
  message: string;
}

export interface GitCheckpointResultDto {
  ok: boolean;
  checkpoints: GitCheckpointDto[];
  message: string;
}

export interface CodeFileEntryDto {
  path: string;
  name: string;
  language: string;
  score: number;
  sizeBytes: number;
  /** A folder: only when folders were asked for. */
  isFolder: boolean;
}

export interface CodeFilesListDto {
  files: CodeFileEntryDto[];
  totalCount: number;
  truncated: boolean;
}

export interface CodeFileContentDto {
  relativePath: string;
  content: string;
  lineCount: number;
  language: string;
  truncated: boolean;
}

export interface CodeTerminalExecDto {
  exitCode: number;
  outputLines: string[];
  cwd: string;
  durationMs: number;
  truncated: boolean;
}

export const DEFAULT_GIT_STATUS: GitStatusDto = {
  isGitRepo: false,
  branch: '',
  detached: false,
  initial: false,
  upstream: '',
  ahead: 0,
  behind: 0,
  staged: [],
  unstaged: [],
  untracked: [],
  branches: [],
  worktrees: [],
  recentCommits: [],
};

// ---------------------------------------------------------------------------
// Wave 12A: Real Code Mode, Git & Terminal wrappers
// ---------------------------------------------------------------------------

function normalizeCodeProject(raw: Partial<CodeProjectDto> | null | undefined): CodeProjectDto {
  return {
    id: typeof raw?.id === 'string' ? raw.id : '',
    name: typeof raw?.name === 'string' ? raw.name : '',
    rootPath: typeof raw?.rootPath === 'string' ? raw.rootPath : '',
    addedAt: typeof raw?.addedAt === 'string' ? raw.addedAt : '',
    isGitRepo: Boolean(raw?.isGitRepo),
    currentBranch: typeof raw?.currentBranch === 'string' ? raw.currentBranch : '',
    dirtyCount: typeof raw?.dirtyCount === 'number' && Number.isFinite(raw.dirtyCount)
      ? Math.max(0, Math.floor(raw.dirtyCount))
      : 0,
  };
}

function normalizeGitFileEntry(raw: Partial<GitFileEntryDto> | null | undefined): GitFileEntryDto {
  return {
    path: typeof raw?.path === 'string' ? raw.path : '',
    oldPath: typeof raw?.oldPath === 'string' ? raw.oldPath : '',
    status: typeof raw?.status === 'string' ? raw.status : 'modified',
    letter: typeof raw?.letter === 'string' ? raw.letter : 'M',
    stagedCode: typeof raw?.stagedCode === 'string' ? raw.stagedCode : '.',
    unstagedCode: typeof raw?.unstagedCode === 'string' ? raw.unstagedCode : '.',
  };
}

function normalizeGitStatus(raw: Partial<GitStatusDto> | null | undefined): GitStatusDto {
  return {
    isGitRepo: Boolean(raw?.isGitRepo),
    branch: typeof raw?.branch === 'string' ? raw.branch : '',
    detached: Boolean(raw?.detached),
    initial: Boolean(raw?.initial),
    upstream: typeof raw?.upstream === 'string' ? raw.upstream : '',
    ahead: typeof raw?.ahead === 'number' ? Math.max(0, Math.floor(raw.ahead)) : 0,
    behind: typeof raw?.behind === 'number' ? Math.max(0, Math.floor(raw.behind)) : 0,
    staged: Array.isArray(raw?.staged) ? raw.staged.map(normalizeGitFileEntry) : [],
    unstaged: Array.isArray(raw?.unstaged) ? raw.unstaged.map(normalizeGitFileEntry) : [],
    untracked: Array.isArray(raw?.untracked) ? raw.untracked.map(normalizeGitFileEntry) : [],
    branches: Array.isArray(raw?.branches)
      ? raw.branches
          .filter((b): b is GitBranchDto => Boolean(b && typeof b.name === 'string'))
          .map((b) => ({
            name: b.name,
            current: Boolean(b.current),
            remote: Boolean(b.remote),
            upstream: typeof b.upstream === 'string' ? b.upstream : '',
            ahead: typeof b.ahead === 'number' ? Math.max(0, Math.floor(b.ahead)) : 0,
            behind: typeof b.behind === 'number' ? Math.max(0, Math.floor(b.behind)) : 0,
            oid: typeof b.oid === 'string' ? b.oid : '',
          }))
      : [],
    worktrees: Array.isArray(raw?.worktrees)
      ? raw.worktrees
          .filter((w): w is GitWorktreeDto => Boolean(w && typeof w.path === 'string'))
          .map((w) => ({
            path: w.path,
            branch: typeof w.branch === 'string' ? w.branch : '',
            head: typeof w.head === 'string' ? w.head : '',
            bare: Boolean(w.bare),
            detached: Boolean(w.detached),
            locked: Boolean(w.locked),
          }))
      : [],
    recentCommits: Array.isArray(raw?.recentCommits)
      ? raw.recentCommits
          .filter((c): c is GitCommitDto => Boolean(c && typeof c.oid === 'string'))
          .map((c) => ({
            oid: c.oid,
            shortOid: typeof c.shortOid === 'string' ? c.shortOid : c.oid.slice(0, 7),
            authorName: typeof c.authorName === 'string' ? c.authorName : '',
            authorEmail: typeof c.authorEmail === 'string' ? c.authorEmail : '',
            authorTime: typeof c.authorTime === 'number' ? c.authorTime : 0,
            subject: typeof c.subject === 'string' ? c.subject : '',
          }))
      : [],
  };
}

function normalizeDiffLine(raw: Partial<GitDiffLineDto> | null | undefined): GitDiffLineDto {
  const kind: GitDiffLineKind =
    raw?.kind === 'add' || raw?.kind === 'del' || raw?.kind === 'meta' ? raw.kind : 'context';
  return {
    kind,
    prefix: typeof raw?.prefix === 'string' ? raw.prefix : ' ',
    text: typeof raw?.text === 'string' ? raw.text : '',
    ...(typeof raw?.oldLine === 'number' ? { oldLine: raw.oldLine } : {}),
    ...(typeof raw?.newLine === 'number' ? { newLine: raw.newLine } : {}),
  };
}

function normalizeDiffHunk(raw: Partial<DiffHunkDto> | null | undefined): DiffHunkDto {
  return {
    header: typeof raw?.header === 'string' ? raw.header : '',
    oldStart: typeof raw?.oldStart === 'number' ? raw.oldStart : 0,
    oldLines: typeof raw?.oldLines === 'number' ? raw.oldLines : 0,
    newStart: typeof raw?.newStart === 'number' ? raw.newStart : 0,
    newLines: typeof raw?.newLines === 'number' ? raw.newLines : 0,
    section: typeof raw?.section === 'string' ? raw.section : '',
    lines: Array.isArray(raw?.lines) ? raw.lines.map(normalizeDiffLine) : [],
  };
}

function normalizeCheckpoint(raw: Partial<GitCheckpointDto> | null | undefined): GitCheckpointDto {
  const index = typeof raw?.index === 'number' ? Math.max(0, Math.floor(raw.index)) : 0;
  return {
    stashRef:
      typeof raw?.stashRef === 'string' && raw.stashRef.length > 0
        ? raw.stashRef
        : `stash@{${index}}`,
    index,
    oid: typeof raw?.oid === 'string' ? raw.oid : '',
    time: typeof raw?.time === 'number' ? raw.time : 0,
    branch: typeof raw?.branch === 'string' ? raw.branch : '',
    message: typeof raw?.message === 'string' ? raw.message : '',
  };
}

export async function codeProjectsList(): Promise<CodeProjectDto[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  try {
    const res = await invoke<Array<Partial<CodeProjectDto>>>('code_projects_list');
    if (!Array.isArray(res)) {
      return [];
    }
    return res
      .filter((p): p is Partial<CodeProjectDto> => Boolean(p && typeof p.id === 'string'))
      .map(normalizeCodeProject);
  } catch {
    return [];
  }
}

export async function codeProjectsAdd(rootPath: string, name?: string): Promise<CodeProjectDto> {
  if (!isTauriRuntime()) {
    throw new Error('Code Mode local repositories are available only in the native desktop or Android app.');
  }
  const args: { rootPath: string; name?: string } = { rootPath };
  if (typeof name === 'string' && name.trim().length > 0) {
    args.name = name.trim();
  }
  const res = await invoke<Partial<CodeProjectDto>>('code_projects_add', args);
  return normalizeCodeProject(res);
}

export async function codeProjectsRemove(projectId: string): Promise<CodeOkDto> {
  if (!isTauriRuntime()) {
    return { ok: false };
  }
  const res = await invoke<Partial<CodeOkDto>>('code_projects_remove', { projectId });
  return { ok: Boolean(res?.ok) };
}

export async function codeGitStatus(projectId: string): Promise<GitStatusDto> {
  if (!isTauriRuntime()) {
    return { ...DEFAULT_GIT_STATUS };
  }
  const res = await invoke<Partial<GitStatusDto>>('code_git_status', { projectId });
  return normalizeGitStatus(res);
}

export async function codeGitDiff(
  projectId: string,
  filePath: string,
  staged: boolean,
): Promise<GitDiffDto> {
  if (!isTauriRuntime()) {
    return { filePath, staged, isBinary: false, hunks: [], rawDiff: '', truncated: false };
  }
  const res = await invoke<Partial<GitDiffDto>>('code_git_diff', { projectId, filePath, staged });
  return {
    filePath: typeof res?.filePath === 'string' ? res.filePath : filePath,
    staged: typeof res?.staged === 'boolean' ? res.staged : staged,
    isBinary: Boolean(res?.isBinary),
    hunks: Array.isArray(res?.hunks) ? res.hunks.map(normalizeDiffHunk) : [],
    rawDiff: typeof res?.rawDiff === 'string' ? res.rawDiff : '',
    truncated: Boolean(res?.truncated),
  };
}

export async function codeGitStage(
  projectId: string,
  paths: string[],
  unstage: boolean,
): Promise<GitStatusDto> {
  if (!isTauriRuntime()) {
    throw new Error('Git staging is available only in the native desktop or Android app.');
  }
  const res = await invoke<Partial<GitStatusDto>>('code_git_stage', {
    projectId,
    paths,
    unstage,
  });
  return normalizeGitStatus(res);
}

export async function codeGitDiscard(projectId: string, paths: string[]): Promise<CodeOkDto> {
  if (!isTauriRuntime()) {
    return { ok: false };
  }
  const res = await invoke<Partial<CodeOkDto>>('code_git_discard', { projectId, paths });
  return { ok: Boolean(res?.ok) };
}

export async function codeGitCommit(
  projectId: string,
  message: string,
): Promise<GitCommitResultDto> {
  if (!isTauriRuntime()) {
    throw new Error('Git commit is available only in the native desktop or Android app.');
  }
  const res = await invoke<Partial<GitCommitResultDto>>('code_git_commit', {
    projectId,
    message,
  });
  return {
    ok: Boolean(res?.ok),
    commitSha: typeof res?.commitSha === 'string' ? res.commitSha : '',
    summary: typeof res?.summary === 'string' ? res.summary : '',
  };
}

export async function codeGitSwitchBranch(
  projectId: string,
  branch: string,
  create: boolean,
): Promise<GitBranchSwitchResultDto> {
  if (!isTauriRuntime()) {
    throw new Error('Git branches are available only in the native desktop or Android app.');
  }
  const res = await invoke<Partial<GitBranchSwitchResultDto>>('code_git_switch_branch', {
    projectId,
    branch,
    create,
  });
  return {
    ok: Boolean(res?.ok),
    branch: typeof res?.branch === 'string' ? res.branch : branch,
  };
}

export async function codeGitCheckpoint(
  projectId: string,
  options?: { action?: GitCheckpointAction; label?: string; stashRef?: string },
): Promise<GitCheckpointResultDto> {
  if (!isTauriRuntime()) {
    return { ok: false, checkpoints: [], message: '' };
  }
  const args: {
    projectId: string;
    action?: GitCheckpointAction;
    label?: string;
    stashRef?: string;
  } = { projectId };
  if (options?.action) {
    args.action = options.action;
  }
  if (typeof options?.label === 'string' && options.label.trim().length > 0) {
    args.label = options.label.trim();
  }
  if (typeof options?.stashRef === 'string' && options.stashRef.trim().length > 0) {
    args.stashRef = options.stashRef.trim();
  }
  const res = await invoke<Partial<GitCheckpointResultDto>>('code_git_checkpoint', args);
  return {
    ok: Boolean(res?.ok),
    checkpoints: Array.isArray(res?.checkpoints) ? res.checkpoints.map(normalizeCheckpoint) : [],
    message: typeof res?.message === 'string' ? res.message : '',
  };
}

export async function codeFilesList(
  projectId: string,
  options?: { query?: string; limit?: number; folders?: boolean },
): Promise<CodeFilesListDto> {
  if (!isTauriRuntime()) {
    return { files: [], totalCount: 0, truncated: false };
  }
  const args: { projectId: string; query?: string; limit?: number; folders?: boolean } = {
    projectId,
  };
  if (typeof options?.query === 'string' && options.query.trim().length > 0) {
    args.query = options.query.trim();
  }
  if (options?.folders) {
    args.folders = true;
  }
  if (typeof options?.limit === 'number' && Number.isFinite(options.limit) && options.limit > 0) {
    args.limit = Math.floor(options.limit);
  }
  const res = await invoke<Partial<CodeFilesListDto>>('code_files_list', args);
  const files = Array.isArray(res?.files)
    ? res.files
        .filter((f): f is CodeFileEntryDto => Boolean(f && typeof f.path === 'string'))
        .map((f) => ({
          path: f.path,
          name: typeof f.name === 'string' ? f.name : f.path.split('/').pop() ?? f.path,
          language: typeof f.language === 'string' ? f.language : '',
          score: typeof f.score === 'number' ? f.score : 0,
          sizeBytes: typeof f.sizeBytes === 'number' ? Math.max(0, Math.floor(f.sizeBytes)) : 0,
          isFolder: f.isFolder === true,
        }))
    : [];
  return {
    files,
    totalCount: typeof res?.totalCount === 'number' ? Math.max(0, Math.floor(res.totalCount)) : files.length,
    truncated: Boolean(res?.truncated),
  };
}

export async function codeFileRead(
  projectId: string,
  relativePath: string,
): Promise<CodeFileContentDto> {
  if (!isTauriRuntime()) {
    throw new Error('Reading local repository files is available only in the native desktop or Android app.');
  }
  const res = await invoke<Partial<CodeFileContentDto>>('code_file_read', {
    projectId,
    relativePath,
  });
  return {
    relativePath: typeof res?.relativePath === 'string' ? res.relativePath : relativePath,
    content: typeof res?.content === 'string' ? res.content : '',
    lineCount: typeof res?.lineCount === 'number' ? Math.max(0, Math.floor(res.lineCount)) : 0,
    language: typeof res?.language === 'string' ? res.language : '',
    truncated: Boolean(res?.truncated),
  };
}

export async function codeTerminalExec(
  projectId: string,
  command: string,
  options?: { cols?: number; rows?: number },
): Promise<CodeTerminalExecDto> {
  if (!isTauriRuntime()) {
    throw new Error('Integrated terminal is available only in the native desktop or Android app.');
  }
  const args: { projectId: string; command: string; cols?: number; rows?: number } = {
    projectId,
    command,
  };
  if (typeof options?.cols === 'number' && Number.isFinite(options.cols)) {
    args.cols = Math.floor(options.cols);
  }
  if (typeof options?.rows === 'number' && Number.isFinite(options.rows)) {
    args.rows = Math.floor(options.rows);
  }
  const res = await invoke<Partial<CodeTerminalExecDto>>('code_terminal_exec', args);
  return {
    exitCode: typeof res?.exitCode === 'number' ? res.exitCode : -1,
    outputLines: Array.isArray(res?.outputLines)
      ? res.outputLines.filter((l): l is string => typeof l === 'string')
      : [],
    cwd: typeof res?.cwd === 'string' ? res.cwd : '',
    durationMs: typeof res?.durationMs === 'number' ? Math.max(0, Math.floor(res.durationMs)) : 0,
    truncated: Boolean(res?.truncated),
  };
}

// Wave 12B: ACP Coding Agents, Usage & Limits, Secret Drop & Tailscale Pairing
// ---------------------------------------------------------------------------

export const ACP_EVENT = 'brulion://acp-event';

const ACP_DESKTOP_ONLY_MSG =
  'ACP coding agents, usage scanning, secret drop, and Tailscale pairing require the native Tauri app.';

const SCRIPTED_ACP_HARNESS_ONLY_MSG =
  'Scripted ACP harness is only available when the UI flow test harness is explicitly enabled';

/**
 * Strictly opt-in scripted ACP transport interface for browser UI flow testing
 * (`docs/UI-FLOW-SPEC.md` §4.1.4, Phase F3). Unreachable in production builds and default sessions.
 */
export interface ScriptedAcpTransport {
  discoverAgents: () => Promise<AcpDiscoverResultDto>;
  manageAgents: (options: AcpAgentsManageOptions) => Promise<AcpAgentsManageDto>;
  startSession: (options: AcpSessionStartOptions) => Promise<AcpSessionStartDto>;
  sendSession: (sessionId: string, prompt: string, mode?: string) => Promise<AcpSessionSendDto>;
  setSessionOption: (
    sessionId: string,
    optionId: string,
    value: string,
  ) => Promise<AcpSessionOptionResultDto>;
  queueSession: (sessionId: string, prompt: string, steer?: boolean) => Promise<AcpQueueResultDto>;
  resumeSessionQueue: (sessionId: string) => Promise<AcpQueueResultDto>;
  respondPermission: (
    sessionId: string,
    requestId: string,
    approved: boolean,
    optionId?: string,
  ) => Promise<AcpOkDto>;
  cancelSession: (sessionId: string) => Promise<AcpOkDto>;
  stopSession: (sessionId: string) => Promise<AcpOkDto>;
  pollSession: (sessionId: string) => Promise<AcpSessionPollDto>;
  subscribeEvents: (listener: (event: AcpEventDto) => void) => Promise<() => void>;
  threadSession: (args: {
    threadId: string;
    project?: string;
    mode?: string;
    model?: string;
    sync?: boolean;
  }) => Promise<AcpThreadSessionDto>;
  threadSend: (args: AcpThreadSendArgs) => Promise<AcpThreadSendResultDto>;
  threadSetNotesAccess: (
    threadId: string,
    notesAccess: boolean,
  ) => Promise<AcpThreadNotesAccessDto>;
  threadDelegate: (args: AcpThreadDelegateArgs) => Promise<AcpThreadSendResultDto>;
}

let scriptedAcpHarness: ScriptedAcpTransport | null = null;

function isLoopbackHarnessHost(hostname: string): boolean {
  const normalized = hostname.trim().toLowerCase();
  return (
    normalized === '127.0.0.1' ||
    normalized === 'localhost' ||
    normalized === '[::1]' ||
    normalized === '::1'
  );
}

/**
 * Mirrors `flowHarness.ts::isFlowHarnessBootRequested` without introducing a circular import.
 * Strictly returns `false` on Tauri runtimes and default/production browser sessions.
 */
function isFlowHarnessOptInPresent(): boolean {
  if (isTauriRuntime() || typeof window === 'undefined') {
    return false;
  }
  const win = window as Window & {
    __BRULION_FLOW_HARNESS_BOOT__?: unknown;
    __BRULION_FLOW_HARNESS__?: { isActive?: () => boolean };
  };
  const preBoot = win.__BRULION_FLOW_HARNESS_BOOT__;
  if (preBoot === true || (typeof preBoot === 'object' && preBoot !== null)) {
    return true;
  }
  if (win.__BRULION_FLOW_HARNESS__?.isActive?.() === true) {
    return true;
  }
  const search = win.location?.search ?? '';
  const hostname = win.location?.hostname ?? '';
  if (!search || !isLoopbackHarnessHost(hostname)) {
    return false;
  }
  const raw = new URLSearchParams(search).get('flowHarness');
  return raw === '1' || raw === 'true';
}

/**
 * Registers (or clears with `null`) the opt-in scripted ACP browser harness.
 * Throws explicitly outside harness mode or inside a native Tauri runtime.
 */
export function registerScriptedAcpHarness(provider: ScriptedAcpTransport | null): void {
  if (provider === null) {
    scriptedAcpHarness = null;
    return;
  }
  if (!isFlowHarnessOptInPresent()) {
    scriptedAcpHarness = null;
    throw new Error(SCRIPTED_ACP_HARNESS_ONLY_MSG);
  }
  scriptedAcpHarness = provider;
}

/**
 * Returns the active scripted ACP harness ONLY when `!isTauriRuntime()` and flow harness opt-in
 * is explicitly present. Always returns `null` in default production boot.
 */
export function getScriptedAcpHarness(): ScriptedAcpTransport | null {
  if (!scriptedAcpHarness || !isFlowHarnessOptInPresent()) {
    return null;
  }
  return scriptedAcpHarness;
}

/** Whether the opt-in scripted ACP browser harness is currently registered and active. */
export function isScriptedAcpHarnessActive(): boolean {
  return getScriptedAcpHarness() !== null;
}

/** Whether an ACP transport is available (native Tauri runtime OR opt-in flow harness). */
export function isAcpTransportAvailable(): boolean {
  return isTauriRuntime() || isScriptedAcpHarnessActive();
}

export interface AcpOkDto {
  ok: boolean;
}

export interface AcpAgentInfoDto {
  id: string;
  name: string;
  command: string;
  args: string[];
  installed: boolean;
  resolvedPath?: string;
  protocol: string;
  note?: string;
}

export interface PersistedAcpAgentDto {
  id: string;
  name: string;
  command: string;
  args: string[];
}

export interface AcpAgentsManageOptions {
  action: 'list' | 'add' | 'remove';
  id?: string;
  name?: string;
  command?: string;
  args?: string[];
}

export interface AcpAgentsManageDto {
  agents: AcpAgentInfoDto[];
  customAgents: PersistedAcpAgentDto[];
  message?: string;
}

export interface AcpConfigChoiceDto {
  value: string;
  name: string;
  description?: string;
  group?: string;
}

export interface AcpConfigOptionDto {
  id: string;
  name: string;
  description?: string;
  category?: string;
  boolean: boolean;
  currentValue: unknown;
  choices: AcpConfigChoiceDto[];
  via: string;
}

export interface AcpSlashCommandDto {
  name: string;
  description?: string;
  hint?: string;
}

export interface AcpSessionUsageDto {
  used: number;
  size: number;
  cost?: number;
  currency?: string;
}

export interface AcpSessionInfoDto {
  title?: string;
  options: AcpConfigOptionDto[];
  commands: AcpSlashCommandDto[];
  usage?: AcpSessionUsageDto;
}

export interface AcpSessionOptionResultDto {
  ok: boolean;
  sessionInfo?: AcpSessionInfoDto;
}

export interface AcpQueueResultDto {
  ok: boolean;
  queuedPrompts: string[];
  queueHeld: boolean;
  status: string;
}

export interface AcpActiveSessionSummaryDto {
  sessionId: string;
  agentId: string;
  agentName: string;
  workingDir: string;
  status: string;
}

export interface AcpDiscoverResultDto {
  agents: AcpAgentInfoDto[];
  activeSession?: AcpActiveSessionSummaryDto;
}

export interface AcpCapabilitiesDto {
  agentName: string;
  agentVersion: string;
  images: boolean;
  embeddedContext: boolean;
  resumes: boolean;
  protocolVersion: number;
}

export interface AcpSessionStartOptions {
  agentId: string;
  workingDir: string;
  customCommand?: string;
  customArgs?: string[];
  targetDeviceId?: string;
  notesAccess?: boolean;
  resumeSessionId?: string;
  project?: string;
  branch?: string;
}

export interface AcpSessionStartDto {
  sessionId: string;
  agentId: string;
  workingDir: string;
  capabilities: AcpCapabilitiesDto;
  status: string;
  notesAccess?: boolean;
  targetDeviceId?: string;
  targetDeviceName?: string;
}

export interface AcpSessionSendDto {
  ok: boolean;
  turnId: string;
}

export interface AcpPermissionOptionDto {
  id: string;
  name: string;
  kind: string;
}

export interface AcpDiffDto {
  path: string;
  oldText: string;
  newText: string;
}

export interface AcpApprovalRequestDto {
  requestId: string;
  title: string;
  kind: string;
  details: string;
  plan: string;
  options: AcpPermissionOptionDto[];
  diffs: AcpDiffDto[];
}

export interface AcpMessageDto {
  id: string;
  role: 'user' | 'assistant' | 'system' | string;
  text: string;
  thoughts?: string;
  status?: string;
  turnId?: string;
  timestampMs: number;
}

export interface AcpToolCallDto {
  id?: string;
  title: string;
  kind: string;
  status: string;
  output?: string;
  diff?: AcpDiffDto;
  paths?: string[];
  background?: boolean;
}

export interface AcpPlanEntryDto {
  content: string;
  status: string;
  priority?: string;
}

export interface AcpActivityDto {
  status?: string;
  tools: AcpToolCallDto[];
  plan: AcpPlanEntryDto[];
}

export type AcpEventKind =
  | 'delta'
  | 'toolApproval'
  | 'sessionInfo'
  | 'activity'
  | 'status'
  | 'done'
  | 'error';

export interface AcpEventDto {
  sessionId: string;
  kind: AcpEventKind | string;
  turnId?: string;
  text?: string;
  delta?: string;
  thoughts?: string;
  status?: string;
  message?: string;
  stopReason?: string;
  error?: string;
  approval?: AcpApprovalRequestDto;
  sessionInfo?: AcpSessionInfoDto;
  activity?: AcpActivityDto;
  timestampMs: number;
}

export interface AcpSessionPollDto {
  sessionId: string;
  acpSessionId?: string;
  agentId: string;
  agentName: string;
  workingDir: string;
  status: string;
  notesAccess?: boolean;
  capabilities: AcpCapabilitiesDto;
  messages: AcpMessageDto[];
  pendingApprovals: AcpApprovalRequestDto[];
  events: AcpEventDto[];
  sessionInfo?: AcpSessionInfoDto;
  activity?: AcpActivityDto;
  queuedPrompts?: string[];
  queueHeld?: boolean;
  error?: string;
}

export interface AgentUsageModelDto {
  model: string;
  normalizedModel: string;
  provider: string;
  inputTokens: number;
  outputTokens: number;
  cacheReadTokens: number;
  cacheWriteTokens: number;
  reasoningTokens: number;
  totalTokens: number;
  requests: number;
  estimatedCostUsd: number;
  costKnown: boolean;
}

export interface AgentUsageProviderDto {
  provider: string;
  found: boolean;
  files: number;
  inputTokens: number;
  outputTokens: number;
  cacheReadTokens: number;
  cacheWriteTokens: number;
  totalTokens: number;
  requests: number;
  estimatedCostUsd: number;
}

export interface AgentUsageDayDto {
  date: string;
  totalTokens: number;
  requests: number;
  estimatedCostUsd: number;
}

export interface AgentUsageSummaryDto {
  days: number;
  pricesAsOf: string;
  inputTokens: number;
  outputTokens: number;
  cachedTokens: number;
  cacheReadTokens: number;
  cacheWriteTokens: number;
  reasoningTokens: number;
  totalTokens: number;
  requests: number;
  estimatedCostUsd: number;
  costKnown: boolean;
  providers: AgentUsageProviderDto[];
  models: AgentUsageModelDto[];
  daily: AgentUsageDayDto[];
}

export interface AgentLimitWindowDto {
  id: string;
  label: string;
  kind: string;
  usedPercent: number;
  level: 'normal' | 'warning' | 'danger' | string;
  resetsAt?: string;
  resetsAtMs?: number;
}

export interface AgentLimitAccountDto {
  provider: string;
  accountLabel: string;
  plan: string;
  signedIn: boolean;
  status: string;
  windows: AgentLimitWindowDto[];
}

export interface AgentLimitsStatusDto {
  accounts: AgentLimitAccountDto[];
}

export interface SecretDropCreateOptions {
  owner: string;
  label: string;
  secretValue: string;
  lifetimeSeconds?: number;
}

export interface SecretDropInfoDto {
  id: string;
  owner: string;
  label: string;
  filePath: string;
  createdAtMs: number;
  expiresAtMs: number;
  maskedPreview: string;
}

export type SecretDropAction = 'list' | 'discard' | 'discardAll';

export interface SecretDropListDto {
  drops: SecretDropInfoDto[];
  discardedCount: number;
}

export interface TailscalePeerDto {
  dnsName: string;
  hostName: string;
  os: string;
  online: boolean;
  isOwnDevice: boolean;
}

export interface TailscaleStatusDto {
  available: boolean;
  running: boolean;
  backendState: string;
  dnsName: string;
  hostName: string;
  ipv4?: string;
  login: string;
  displayName: string;
  tailnet: string;
  peers: TailscalePeerDto[];
  error?: string;
}

export interface AcpPairedDeviceDto {
  id: string;
  name: string;
  host: string;
  url: string;
  hasToken: boolean;
  tailnetTrusted: boolean;
  trustReason: string;
  deviceKind: string;
  scopes: string[];
  agents: string[];
  pairedAt: string;
}

export interface AcpInspectedOfferDto {
  valid: boolean;
  url: string;
  host: string;
  displayName: string;
  isTailnetHost: boolean;
  askWhois: boolean;
  serveHeader: boolean;
  trusted: boolean;
  trustReason: string;
  hasPairingCode: boolean;
  hasToken: boolean;
  agents: string[];
  error?: string;
}

export interface AcpNotebookOfferDto {
  url: string;
  host: string;
  agents: string[];
}

export type AcpDevicesAction = 'status' | 'pair' | 'remove' | 'inspectOffer';

export interface AcpDevicesManageOptions {
  action: AcpDevicesAction;
  offerOrUrl?: string;
  deviceId?: string;
  name?: string;
}

export interface AcpDevicesManageDto {
  ok: boolean;
  action: string;
  tailscale: TailscaleStatusDto;
  devices: AcpPairedDeviceDto[];
  notebookOffers: AcpNotebookOfferDto[];
  inspectedOffer?: AcpInspectedOfferDto;
  message?: string;
}

export const DEFAULT_ACP_DISCOVER_RESULT: AcpDiscoverResultDto = {
  agents: [],
};

export const DEFAULT_AGENT_USAGE_SUMMARY: AgentUsageSummaryDto = {
  days: 30,
  pricesAsOf: '',
  inputTokens: 0,
  outputTokens: 0,
  cachedTokens: 0,
  cacheReadTokens: 0,
  cacheWriteTokens: 0,
  reasoningTokens: 0,
  totalTokens: 0,
  requests: 0,
  estimatedCostUsd: 0,
  costKnown: true,
  providers: [],
  models: [],
  daily: [],
};

export const DEFAULT_AGENT_LIMITS_STATUS: AgentLimitsStatusDto = {
  accounts: [],
};

export const DEFAULT_TAILSCALE_STATUS: TailscaleStatusDto = {
  available: false,
  running: false,
  backendState: 'Offline',
  dnsName: '',
  hostName: '',
  login: '',
  displayName: '',
  tailnet: '',
  peers: [],
};

export const DEFAULT_ACP_DEVICES_MANAGE: AcpDevicesManageDto = {
  ok: false,
  action: 'status',
  tailscale: DEFAULT_TAILSCALE_STATUS,
  devices: [],
  notebookOffers: [],
};

function normalizeAcpCapabilities(
  raw: Partial<AcpCapabilitiesDto> | null | undefined,
  fallbackName = '',
): AcpCapabilitiesDto {
  return {
    agentName: typeof raw?.agentName === 'string' ? raw.agentName : fallbackName,
    agentVersion: typeof raw?.agentVersion === 'string' ? raw.agentVersion : '',
    images: Boolean(raw?.images),
    embeddedContext: Boolean(raw?.embeddedContext),
    resumes: Boolean(raw?.resumes),
    protocolVersion: typeof raw?.protocolVersion === 'number' ? raw.protocolVersion : 1,
  };
}

function normalizeTailscaleStatus(
  raw: Partial<TailscaleStatusDto> | null | undefined,
): TailscaleStatusDto {
  return {
    available: Boolean(raw?.available),
    running: Boolean(raw?.running),
    backendState: typeof raw?.backendState === 'string' ? raw.backendState : 'Offline',
    dnsName: typeof raw?.dnsName === 'string' ? raw.dnsName : '',
    hostName: typeof raw?.hostName === 'string' ? raw.hostName : '',
    ...(typeof raw?.ipv4 === 'string' && raw.ipv4.length > 0 ? { ipv4: raw.ipv4 } : {}),
    login: typeof raw?.login === 'string' ? raw.login : '',
    displayName: typeof raw?.displayName === 'string' ? raw.displayName : '',
    tailnet: typeof raw?.tailnet === 'string' ? raw.tailnet : '',
    peers: Array.isArray(raw?.peers) ? raw.peers : [],
    ...(typeof raw?.error === 'string' && raw.error.length > 0 ? { error: raw.error } : {}),
  };
}

function normalizeAcpAgents(raw: unknown): AcpAgentInfoDto[] {
  if (!Array.isArray(raw)) return [];
  return raw
    .filter((a): a is AcpAgentInfoDto => Boolean(a && typeof a.id === 'string'))
    .map((a) => ({
      id: a.id,
      name: typeof a.name === 'string' ? a.name : a.id,
      command: typeof a.command === 'string' ? a.command : a.id,
      args: Array.isArray(a.args)
        ? a.args.filter((arg): arg is string => typeof arg === 'string')
        : [],
      installed: Boolean(a.installed),
      ...(typeof a.resolvedPath === 'string' && a.resolvedPath.length > 0
        ? { resolvedPath: a.resolvedPath }
        : {}),
      protocol: typeof a.protocol === 'string' ? a.protocol : 'acp',
      ...(typeof a.note === 'string' && a.note.length > 0 ? { note: a.note } : {}),
    }));
}

function normalizePersistedAcpAgents(raw: unknown): PersistedAcpAgentDto[] {
  if (!Array.isArray(raw)) return [];
  return raw
    .filter((a): a is PersistedAcpAgentDto => Boolean(a && typeof a.id === 'string'))
    .map((a) => ({
      id: a.id,
      name: typeof a.name === 'string' ? a.name : a.id,
      command: typeof a.command === 'string' ? a.command : '',
      args: Array.isArray(a.args)
        ? a.args.filter((arg): arg is string => typeof arg === 'string')
        : [],
    }));
}

function normalizeAcpQueueResult(raw: Partial<AcpQueueResultDto> | null | undefined): AcpQueueResultDto {
  return {
    ok: Boolean(raw?.ok),
    queuedPrompts: Array.isArray(raw?.queuedPrompts)
      ? raw.queuedPrompts.filter((p): p is string => typeof p === 'string')
      : [],
    queueHeld: Boolean(raw?.queueHeld),
    status: typeof raw?.status === 'string' ? raw.status : 'stopped',
  };
}

export async function acpDiscoverAgents(): Promise<AcpDiscoverResultDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.discoverAgents();
  }
  if (!isTauriRuntime()) {
    return { agents: [] };
  }
  try {
    const res = await invoke<Partial<AcpDiscoverResultDto>>('acp_discover_agents', {});
    return {
      agents: normalizeAcpAgents(res?.agents),
      ...(res?.activeSession && typeof res.activeSession.sessionId === 'string'
        ? { activeSession: res.activeSession }
        : {}),
    };
  } catch {
    return { agents: [] };
  }
}

export async function acpAgentsManage(
  options: AcpAgentsManageOptions,
): Promise<AcpAgentsManageDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.manageAgents(options);
  }
  if (!isTauriRuntime()) {
    return { agents: [], customAgents: [] };
  }
  const args: Record<string, unknown> = { action: options.action };
  if (typeof options.id === 'string' && options.id.trim().length > 0) {
    args.id = options.id.trim();
  }
  if (typeof options.name === 'string' && options.name.trim().length > 0) {
    args.name = options.name.trim();
  }
  if (typeof options.command === 'string' && options.command.trim().length > 0) {
    args.command = options.command.trim();
  }
  if (Array.isArray(options.args)) {
    args.args = options.args;
  }
  const res = await invoke<Partial<AcpAgentsManageDto>>('acp_agents_manage', args);
  return {
    agents: normalizeAcpAgents(res?.agents),
    customAgents: normalizePersistedAcpAgents(res?.customAgents),
    ...(typeof res?.message === 'string' && res.message.length > 0
      ? { message: res.message }
      : {}),
  };
}

export async function acpSessionStart(
  options: AcpSessionStartOptions,
): Promise<AcpSessionStartDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.startSession(options);
  }
  if (!isTauriRuntime()) {
    throw new Error(ACP_DESKTOP_ONLY_MSG);
  }
  const args: Record<string, unknown> = {
    agentId: options.agentId,
    workingDir: options.workingDir,
  };
  if (typeof options.customCommand === 'string' && options.customCommand.trim().length > 0) {
    args.customCommand = options.customCommand.trim();
  }
  if (Array.isArray(options.customArgs) && options.customArgs.length > 0) {
    args.customArgs = options.customArgs;
  }
  if (typeof options.targetDeviceId === 'string' && options.targetDeviceId.trim().length > 0) {
    args.targetDeviceId = options.targetDeviceId.trim();
  }
  if (typeof options.notesAccess === 'boolean') {
    args.notesAccess = options.notesAccess;
  }
  if (typeof options.resumeSessionId === 'string' && options.resumeSessionId.trim().length > 0) {
    args.resumeSessionId = options.resumeSessionId.trim();
  }
  if (typeof options.project === 'string' && options.project.trim().length > 0) {
    args.project = options.project.trim();
  }
  if (typeof options.branch === 'string' && options.branch.trim().length > 0) {
    args.branch = options.branch.trim();
  }
  const res = await invoke<Partial<AcpSessionStartDto>>('acp_session_start', args);
  return {
    sessionId: typeof res?.sessionId === 'string' ? res.sessionId : '',
    agentId: typeof res?.agentId === 'string' ? res.agentId : options.agentId,
    workingDir: typeof res?.workingDir === 'string' ? res.workingDir : options.workingDir,
    capabilities: normalizeAcpCapabilities(res?.capabilities, options.agentId),
    status: typeof res?.status === 'string' ? res.status : 'starting',
    ...(typeof res?.notesAccess === 'boolean' ? { notesAccess: res.notesAccess } : {}),
    ...(typeof res?.targetDeviceId === 'string' && res.targetDeviceId.length > 0
      ? { targetDeviceId: res.targetDeviceId }
      : {}),
    ...(typeof res?.targetDeviceName === 'string' && res.targetDeviceName.length > 0
      ? { targetDeviceName: res.targetDeviceName }
      : {}),
  };
}

export async function acpSessionSend(
  sessionId: string,
  prompt: string,
  mode?: string,
): Promise<AcpSessionSendDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.sendSession(sessionId, prompt, mode);
  }
  if (!isTauriRuntime()) {
    throw new Error(ACP_DESKTOP_ONLY_MSG);
  }
  const args: Record<string, unknown> = { sessionId, prompt };
  if (typeof mode === 'string' && mode.trim().length > 0) {
    args.mode = mode.trim();
  }
  const res = await invoke<Partial<AcpSessionSendDto>>('acp_session_send', args);
  return {
    ok: Boolean(res?.ok),
    turnId: typeof res?.turnId === 'string' ? res.turnId : '',
  };
}

export async function acpSessionSetOption(
  sessionId: string,
  optionId: string,
  value: string,
): Promise<AcpSessionOptionResultDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.setSessionOption(sessionId, optionId, value);
  }
  if (!isTauriRuntime()) {
    return { ok: false };
  }
  const res = await invoke<Partial<AcpSessionOptionResultDto>>('acp_session_set_option', {
    sessionId,
    optionId,
    value,
  });
  return {
    ok: Boolean(res?.ok),
    ...(res?.sessionInfo ? { sessionInfo: res.sessionInfo } : {}),
  };
}

export async function acpSessionQueue(
  sessionId: string,
  prompt: string,
  steer?: boolean,
): Promise<AcpQueueResultDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.queueSession(sessionId, prompt, steer);
  }
  if (!isTauriRuntime()) {
    return { ok: false, queuedPrompts: [], queueHeld: false, status: 'stopped' };
  }
  const res = await invoke<Partial<AcpQueueResultDto>>('acp_session_queue', {
    sessionId,
    prompt,
    ...(typeof steer === 'boolean' ? { steer } : {}),
  });
  return normalizeAcpQueueResult(res);
}

export async function acpSessionResumeQueue(sessionId: string): Promise<AcpQueueResultDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.resumeSessionQueue(sessionId);
  }
  if (!isTauriRuntime()) {
    return { ok: false, queuedPrompts: [], queueHeld: false, status: 'stopped' };
  }
  const res = await invoke<Partial<AcpQueueResultDto>>('acp_session_resume_queue', {
    sessionId,
  });
  return normalizeAcpQueueResult(res);
}

export async function acpSessionRespondPermission(
  sessionId: string,
  requestId: string,
  approved: boolean,
  optionId?: string,
): Promise<AcpOkDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.respondPermission(sessionId, requestId, approved, optionId);
  }
  if (!isTauriRuntime()) {
    return { ok: false };
  }
  const args: Record<string, unknown> = { sessionId, requestId, approved };
  if (typeof optionId === 'string' && optionId.trim().length > 0) {
    args.optionId = optionId.trim();
  }
  const res = await invoke<Partial<AcpOkDto>>('acp_session_respond_permission', args);
  return { ok: Boolean(res?.ok) };
}

export async function acpSessionCancel(sessionId: string): Promise<AcpOkDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.cancelSession(sessionId);
  }
  if (!isTauriRuntime()) {
    return { ok: false };
  }
  const res = await invoke<Partial<AcpOkDto>>('acp_session_cancel', { sessionId });
  return { ok: Boolean(res?.ok) };
}

export async function acpSessionStop(sessionId: string): Promise<AcpOkDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.stopSession(sessionId);
  }
  if (!isTauriRuntime()) {
    return { ok: false };
  }
  const res = await invoke<Partial<AcpOkDto>>('acp_session_stop', { sessionId });
  return { ok: Boolean(res?.ok) };
}

export async function acpSessionPoll(sessionId: string): Promise<AcpSessionPollDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.pollSession(sessionId);
  }
  if (!isTauriRuntime()) {
    return {
      sessionId,
      agentId: '',
      agentName: '',
      workingDir: '',
      status: 'stopped',
      capabilities: normalizeAcpCapabilities(undefined),
      messages: [],
      pendingApprovals: [],
      events: [],
    };
  }
  const res = await invoke<Partial<AcpSessionPollDto>>('acp_session_poll', { sessionId });
  return {
    sessionId: typeof res?.sessionId === 'string' ? res.sessionId : sessionId,
    ...(typeof res?.acpSessionId === 'string' && res.acpSessionId.length > 0
      ? { acpSessionId: res.acpSessionId }
      : {}),
    agentId: typeof res?.agentId === 'string' ? res.agentId : '',
    agentName: typeof res?.agentName === 'string' ? res.agentName : '',
    workingDir: typeof res?.workingDir === 'string' ? res.workingDir : '',
    status: typeof res?.status === 'string' ? res.status : 'stopped',
    ...(typeof res?.notesAccess === 'boolean' ? { notesAccess: res.notesAccess } : {}),
    capabilities: normalizeAcpCapabilities(res?.capabilities),
    messages: Array.isArray(res?.messages) ? res.messages : [],
    pendingApprovals: Array.isArray(res?.pendingApprovals) ? res.pendingApprovals : [],
    events: Array.isArray(res?.events) ? res.events : [],
    ...(res?.sessionInfo ? { sessionInfo: res.sessionInfo } : {}),
    ...(res?.activity ? { activity: res.activity } : {}),
    ...(Array.isArray(res?.queuedPrompts)
      ? {
          queuedPrompts: res.queuedPrompts.filter((p): p is string => typeof p === 'string'),
        }
      : {}),
    ...(typeof res?.queueHeld === 'boolean' ? { queueHeld: res.queueHeld } : {}),
    ...(typeof res?.error === 'string' && res.error.length > 0 ? { error: res.error } : {}),
  };
}

export async function subscribeAcpEvents(
  listener: (event: AcpEventDto) => void,
): Promise<() => void> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.subscribeEvents(listener);
  }
  if (!isTauriRuntime()) {
    return () => {};
  }
  let disposed = false;
  let unlisten: UnlistenFn | null = null;
  try {
    unlisten = await listen<AcpEventDto>(ACP_EVENT, (ev) => {
      if (!disposed && ev.payload && typeof ev.payload.sessionId === 'string') {
        listener(ev.payload);
      }
    });
  } catch {
    return () => {};
  }
  return () => {
    disposed = true;
    const current = unlisten;
    unlisten = null;
    safeUnlisten(current);
  };
}

export async function agentUsageSummary(days?: number): Promise<AgentUsageSummaryDto> {
  const fallbackDays = typeof days === 'number' && days > 0 ? Math.floor(days) : 30;
  if (!isTauriRuntime()) {
    return { ...DEFAULT_AGENT_USAGE_SUMMARY, days: fallbackDays };
  }
  try {
    const args: { days?: number } = {};
    if (typeof days === 'number' && days > 0) {
      args.days = Math.floor(days);
    }
    const res = await invoke<Partial<AgentUsageSummaryDto>>('agent_usage_summary', args);
    return {
      days: typeof res?.days === 'number' ? res.days : fallbackDays,
      pricesAsOf: typeof res?.pricesAsOf === 'string' ? res.pricesAsOf : '',
      inputTokens: typeof res?.inputTokens === 'number' ? res.inputTokens : 0,
      outputTokens: typeof res?.outputTokens === 'number' ? res.outputTokens : 0,
      cachedTokens: typeof res?.cachedTokens === 'number' ? res.cachedTokens : 0,
      cacheReadTokens: typeof res?.cacheReadTokens === 'number' ? res.cacheReadTokens : 0,
      cacheWriteTokens: typeof res?.cacheWriteTokens === 'number' ? res.cacheWriteTokens : 0,
      reasoningTokens: typeof res?.reasoningTokens === 'number' ? res.reasoningTokens : 0,
      totalTokens: typeof res?.totalTokens === 'number' ? res.totalTokens : 0,
      requests: typeof res?.requests === 'number' ? res.requests : 0,
      estimatedCostUsd: typeof res?.estimatedCostUsd === 'number' ? res.estimatedCostUsd : 0,
      costKnown: res?.costKnown !== false,
      providers: Array.isArray(res?.providers) ? res.providers : [],
      models: Array.isArray(res?.models) ? res.models : [],
      daily: Array.isArray(res?.daily) ? res.daily : [],
    };
  } catch {
    return { ...DEFAULT_AGENT_USAGE_SUMMARY, days: fallbackDays };
  }
}

export async function agentLimitsStatus(): Promise<AgentLimitsStatusDto> {
  if (!isTauriRuntime()) {
    return { accounts: [] };
  }
  try {
    const res = await invoke<Partial<AgentLimitsStatusDto>>('agent_limits_status', {});
    return {
      accounts: Array.isArray(res?.accounts) ? res.accounts : [],
    };
  } catch {
    return { accounts: [] };
  }
}

export async function secretDropCreate(
  options: SecretDropCreateOptions,
): Promise<SecretDropInfoDto> {
  if (!isTauriRuntime()) {
    throw new Error(ACP_DESKTOP_ONLY_MSG);
  }
  const args: Record<string, unknown> = {
    owner: options.owner,
    label: options.label,
    secretValue: options.secretValue,
  };
  if (typeof options.lifetimeSeconds === 'number' && options.lifetimeSeconds > 0) {
    args.lifetimeSeconds = Math.floor(options.lifetimeSeconds);
  }
  const res = await invoke<Partial<SecretDropInfoDto>>('secret_drop_create', args);
  return {
    id: typeof res?.id === 'string' ? res.id : '',
    owner: typeof res?.owner === 'string' ? res.owner : options.owner,
    label: typeof res?.label === 'string' ? res.label : options.label,
    filePath: typeof res?.filePath === 'string' ? res.filePath : '',
    createdAtMs: typeof res?.createdAtMs === 'number' ? res.createdAtMs : 0,
    expiresAtMs: typeof res?.expiresAtMs === 'number' ? res.expiresAtMs : 0,
    maskedPreview: typeof res?.maskedPreview === 'string' ? res.maskedPreview : '••••••',
  };
}

export async function secretDropListOrDiscard(
  action: SecretDropAction,
  owner?: string,
): Promise<SecretDropListDto> {
  if (!isTauriRuntime()) {
    return { drops: [], discardedCount: 0 };
  }
  const args: Record<string, unknown> = { action };
  if (typeof owner === 'string' && owner.trim().length > 0) {
    args.owner = owner.trim();
  }
  const res = await invoke<Partial<SecretDropListDto>>('secret_drop_list_or_discard', args);
  return {
    drops: Array.isArray(res?.drops) ? res.drops : [],
    discardedCount: typeof res?.discardedCount === 'number' ? res.discardedCount : 0,
  };
}

export async function acpDevicesManage(
  options: AcpDevicesManageOptions,
): Promise<AcpDevicesManageDto> {
  if (!isTauriRuntime()) {
    return {
      ...DEFAULT_ACP_DEVICES_MANAGE,
      action: options.action,
      tailscale: { ...DEFAULT_TAILSCALE_STATUS },
      devices: [],
      notebookOffers: [],
    };
  }
  const args: Record<string, unknown> = { action: options.action };
  if (typeof options.offerOrUrl === 'string' && options.offerOrUrl.trim().length > 0) {
    args.offerOrUrl = options.offerOrUrl.trim();
  }
  if (typeof options.deviceId === 'string' && options.deviceId.trim().length > 0) {
    args.deviceId = options.deviceId.trim();
  }
  if (typeof options.name === 'string' && options.name.trim().length > 0) {
    args.name = options.name.trim();
  }
  const res = await invoke<Partial<AcpDevicesManageDto>>('acp_devices_manage', args);
  return {
    ok: Boolean(res?.ok),
    action: typeof res?.action === 'string' ? res.action : options.action,
    tailscale: normalizeTailscaleStatus(res?.tailscale),
    devices: Array.isArray(res?.devices) ? res.devices : [],
    notebookOffers: Array.isArray(res?.notebookOffers) ? res.notebookOffers : [],
    ...(res?.inspectedOffer && typeof res.inspectedOffer === 'object'
      ? { inspectedOffer: res.inspectedOffer }
      : {}),
    ...(typeof res?.message === 'string' && res.message.length > 0
      ? { message: res.message }
      : {}),
  };
}

// Wave 12C: PDF Outline & Annotations, Media #t= & Transcripts, Web Picture Download,
// Document Scan to PDF & Local Hybrid Semantic Search DTOs
export interface PdfOutlineEntryDto {
  title: string;
  level: number;
  page: number;
  top: number;
}

export interface PdfAnnotationDto {
  page: number;
  index: number;
  kind: string;
  text: string;
  author: string;
  left: number;
  top: number;
  width: number;
  height: number;
}

export interface PdfInspectResultDto {
  path: string;
  sizeBytes: number;
  outline: PdfOutlineEntryDto[];
  annotations: PdfAnnotationDto[];
}

export interface PdfAddAnnotationOptions {
  relativePath: string;
  page: number;
  text: string;
  author?: string;
}

export interface PdfAddAnnotationResultDto {
  ok: boolean;
  annotationsCount: number;
  error?: string;
}

export type MediaAssetKind = 'audio' | 'video' | 'other';

export interface MediaInspectResultDto {
  path: string;
  kind: MediaAssetKind;
  startSeconds?: number;
  endSeconds?: number;
  formattedTime: string;
  markdownSnippet: string;
  existingTranscript?: string;
}

export interface MediaSaveTranscriptOptions {
  relativePath: string;
  pageId: string;
  transcriptText: string;
  timestampSeconds?: number;
}

export interface MediaSaveTranscriptResultDto {
  ok: boolean;
  pageId: string;
  error?: string;
}

export interface WebPictureDownloadOptions {
  url: string;
  targetName?: string;
  insertIntoPageId?: string;
}

export interface WebPictureDownloadResultDto {
  ok: boolean;
  savedPath: string;
  sizeBytes: number;
  mimeType: string;
  markdownEmbed: string;
  error?: string;
}

export interface DocScanToPdfOptions {
  sourceImagePaths: string[];
  outputName?: string;
  insertIntoPageId?: string;
}

export interface DocScanToPdfResultDto {
  ok: boolean;
  savedPath: string;
  pageCount: number;
  sizeBytes: number;
  markdownEmbed: string;
  error?: string;
}

export interface SemanticStatusDto {
  indexedNotes: number;
  indexedChunks: number;
  lastIndexedAt?: string;
  vectorDim: number;
  available: boolean;
  engine?: 'llama-gguf-e5' | 'openai-embeddings' | 'local-fallback' | string;
  modelId?: string;
  calibrated?: boolean;
  modelDownloaded?: boolean;
  runtimeAvailable?: boolean;
  downloadStatus?: string;
  downloadPercent?: number;
  modelBytes?: number;
  receivedBytes?: number;
}

export interface SemanticReindexResultDto {
  ok: boolean;
  indexedNotes: number;
  indexedChunks: number;
  elapsedMs: number;
  error?: string;
}

export interface SemanticHitDto {
  pageId: string;
  path: string;
  title: string;
  snippet: string;
  score: number;
  semanticScore: number;
  lexicalScore: number;
}

export interface SemanticSearchResultDto {
  query: string;
  hits: SemanticHitDto[];
  indexedChunks: number;
  error?: string;
}

export const DEFAULT_SEMANTIC_STATUS: SemanticStatusDto = {
  indexedNotes: 0,
  indexedChunks: 0,
  vectorDim: 0,
  available: false,
};

// Wave 12C: PDF Outline & Annotations, Media #t=, Web Picture, DocScan & Semantic Search
// ---------------------------------------------------------------------------

const MEDIA_SEMANTIC_NATIVE_ONLY_MSG =
  'PDF inspection, media tools, web picture download, document scanning, and local semantic search require the native Desktop or Android Tauri app.';

export async function pickScanImageFiles(
  options?: PickImportFileOptions,
): Promise<string[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  const normalizedExts = normalizeDialogExtensions(options?.extensions ?? ['jpg', 'jpeg']);
  const dialogOptions: {
    directory: false;
    multiple: true;
    defaultPath?: string;
    title?: string;
    filters?: Array<{ name: string; extensions: string[] }>;
  } = {
    directory: false,
    multiple: true,
  };
  if (options?.defaultPath) {
    dialogOptions.defaultPath = options.defaultPath;
  }
  if (options?.title) {
    dialogOptions.title = options.title;
  }
  if (normalizedExts.length > 0) {
    dialogOptions.filters = [
      {
        name: options?.filterName?.trim() || 'JPEG images',
        extensions: normalizedExts,
      },
    ];
  }
  try {
    const selected = await invoke<string | string[] | null>('plugin:dialog|open', {
      options: dialogOptions,
    });
    if (typeof selected === 'string') {
      const trimmed = selected.trim();
      return trimmed.length > 0 ? [trimmed] : [];
    }
    if (Array.isArray(selected)) {
      return selected
        .filter((entry): entry is string => typeof entry === 'string')
        .map((entry) => entry.trim())
        .filter((entry) => entry.length > 0);
    }
    return [];
  } catch {
    return [];
  }
}

export async function pdfInspect(relativePath: string): Promise<PdfInspectResultDto | null> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      const trimmedPath = relativePath.trim();
      return trimmedPath ? (await loadBrowserParity()).browserPdfInspect(trimmedPath) : null;
    }
    return null;
  }
  const trimmed = relativePath.trim();
  if (!trimmed) {
    return null;
  }
  try {
    const res = await invoke<Partial<PdfInspectResultDto>>('pdf_inspect', {
      relativePath: trimmed,
    });
    const outline: PdfOutlineEntryDto[] = Array.isArray(res?.outline)
      ? res.outline
          .filter((item): item is PdfOutlineEntryDto => Boolean(item && typeof item.title === 'string'))
          .map((item) => ({
            title: item.title,
            level: typeof item.level === 'number' ? item.level : 0,
            page: typeof item.page === 'number' ? item.page : 0,
            top: typeof item.top === 'number' ? item.top : -1,
          }))
      : [];
    const annotations: PdfAnnotationDto[] = Array.isArray(res?.annotations)
      ? res.annotations
          .filter((item): item is PdfAnnotationDto => Boolean(item && typeof item.kind === 'string'))
          .map((item) => ({
            page: typeof item.page === 'number' ? item.page : 1,
            index: typeof item.index === 'number' ? item.index : 0,
            kind: item.kind,
            text: typeof item.text === 'string' ? item.text : '',
            author: typeof item.author === 'string' ? item.author : '',
            left: typeof item.left === 'number' ? item.left : 0,
            top: typeof item.top === 'number' ? item.top : 0,
            width: typeof item.width === 'number' ? item.width : 0,
            height: typeof item.height === 'number' ? item.height : 0,
          }))
      : [];
    return {
      path: typeof res?.path === 'string' ? res.path : trimmed,
      sizeBytes: typeof res?.sizeBytes === 'number' ? res.sizeBytes : 0,
      outline,
      annotations,
    };
  } catch {
    return null;
  }
}

export async function pdfAddAnnotation(
  options: PdfAddAnnotationOptions,
): Promise<PdfAddAnnotationResultDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserPdfAddAnnotation(options);
    }
    return { ok: false, annotationsCount: 0, error: MEDIA_SEMANTIC_NATIVE_ONLY_MSG };
  }
  try {
    const args: Record<string, unknown> = {
      relativePath: options.relativePath.trim(),
      page: Math.max(1, Math.floor(options.page)),
      text: options.text,
    };
    if (typeof options.author === 'string' && options.author.trim().length > 0) {
      args.author = options.author.trim();
    }
    const res = await invoke<Partial<PdfAddAnnotationResultDto>>('pdf_add_annotation', args);
    return {
      ok: Boolean(res?.ok),
      annotationsCount: typeof res?.annotationsCount === 'number' ? res.annotationsCount : 0,
    };
  } catch (err) {
    return {
      ok: false,
      annotationsCount: 0,
      error: extractNativeErrorMessage(err),
    };
  }
}

export async function mediaInspect(
  relativePath: string,
  fragment?: string,
): Promise<MediaInspectResultDto | null> {
  if (!isTauriRuntime()) {
    return null;
  }
  const trimmed = relativePath.trim();
  if (!trimmed) {
    return null;
  }
  try {
    const args: Record<string, unknown> = { relativePath: trimmed };
    if (typeof fragment === 'string' && fragment.trim().length > 0) {
      args.fragment = fragment.trim();
    }
    const res = await invoke<Partial<MediaInspectResultDto>>('media_inspect', args);
    const kind: MediaAssetKind =
      res?.kind === 'audio' || res?.kind === 'video' ? res.kind : 'other';
    return {
      path: typeof res?.path === 'string' ? res.path : trimmed,
      kind,
      ...(typeof res?.startSeconds === 'number' ? { startSeconds: res.startSeconds } : {}),
      ...(typeof res?.endSeconds === 'number' ? { endSeconds: res.endSeconds } : {}),
      formattedTime: typeof res?.formattedTime === 'string' ? res.formattedTime : '0:00',
      markdownSnippet:
        typeof res?.markdownSnippet === 'string' ? res.markdownSnippet : `![[${trimmed}]]`,
      ...(typeof res?.existingTranscript === 'string' && res.existingTranscript.length > 0
        ? { existingTranscript: res.existingTranscript }
        : {}),
    };
  } catch {
    return null;
  }
}

export async function mediaSaveTranscript(
  options: MediaSaveTranscriptOptions,
): Promise<MediaSaveTranscriptResultDto> {
  if (!isTauriRuntime()) {
    return { ok: false, pageId: options.pageId, error: MEDIA_SEMANTIC_NATIVE_ONLY_MSG };
  }
  try {
    const args: Record<string, unknown> = {
      relativePath: options.relativePath.trim(),
      pageId: options.pageId.trim(),
      transcriptText: options.transcriptText,
    };
    if (
      typeof options.timestampSeconds === 'number' &&
      Number.isFinite(options.timestampSeconds) &&
      options.timestampSeconds >= 0
    ) {
      args.timestampSeconds = options.timestampSeconds;
    }
    const res = await invoke<Partial<MediaSaveTranscriptResultDto>>(
      'media_save_transcript',
      args,
    );
    return {
      ok: Boolean(res?.ok),
      pageId: typeof res?.pageId === 'string' ? res.pageId : options.pageId,
    };
  } catch (err) {
    return {
      ok: false,
      pageId: options.pageId,
      error: extractNativeErrorMessage(err),
    };
  }
}

export async function webpictureDownload(
  options: WebPictureDownloadOptions,
): Promise<WebPictureDownloadResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      savedPath: '',
      sizeBytes: 0,
      mimeType: '',
      markdownEmbed: '',
      error: MEDIA_SEMANTIC_NATIVE_ONLY_MSG,
    };
  }
  try {
    const args: Record<string, unknown> = { url: options.url.trim() };
    if (typeof options.targetName === 'string' && options.targetName.trim().length > 0) {
      args.targetName = options.targetName.trim();
    }
    if (
      typeof options.insertIntoPageId === 'string' &&
      options.insertIntoPageId.trim().length > 0
    ) {
      args.insertIntoPageId = options.insertIntoPageId.trim();
    }
    const res = await invoke<Partial<WebPictureDownloadResultDto>>('webpicture_download', args);
    return {
      ok: Boolean(res?.ok),
      savedPath: typeof res?.savedPath === 'string' ? res.savedPath : '',
      sizeBytes: typeof res?.sizeBytes === 'number' ? res.sizeBytes : 0,
      mimeType: typeof res?.mimeType === 'string' ? res.mimeType : '',
      markdownEmbed: typeof res?.markdownEmbed === 'string' ? res.markdownEmbed : '',
    };
  } catch (err) {
    return {
      ok: false,
      savedPath: '',
      sizeBytes: 0,
      mimeType: '',
      markdownEmbed: '',
      error: extractNativeErrorMessage(err),
    };
  }
}

export async function docscanToPdf(
  options: DocScanToPdfOptions,
): Promise<DocScanToPdfResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      savedPath: '',
      pageCount: 0,
      sizeBytes: 0,
      markdownEmbed: '',
      error: MEDIA_SEMANTIC_NATIVE_ONLY_MSG,
    };
  }
  try {
    const args: Record<string, unknown> = {
      sourceImagePaths: options.sourceImagePaths
        .map((p) => p.trim())
        .filter((p) => p.length > 0),
    };
    if (typeof options.outputName === 'string' && options.outputName.trim().length > 0) {
      args.outputName = options.outputName.trim();
    }
    if (
      typeof options.insertIntoPageId === 'string' &&
      options.insertIntoPageId.trim().length > 0
    ) {
      args.insertIntoPageId = options.insertIntoPageId.trim();
    }
    const res = await invoke<Partial<DocScanToPdfResultDto>>('docscan_to_pdf', args);
    return {
      ok: Boolean(res?.ok),
      savedPath: typeof res?.savedPath === 'string' ? res.savedPath : '',
      pageCount: typeof res?.pageCount === 'number' ? res.pageCount : 0,
      sizeBytes: typeof res?.sizeBytes === 'number' ? res.sizeBytes : 0,
      markdownEmbed: typeof res?.markdownEmbed === 'string' ? res.markdownEmbed : '',
    };
  } catch (err) {
    return {
      ok: false,
      savedPath: '',
      pageCount: 0,
      sizeBytes: 0,
      markdownEmbed: '',
      error: extractNativeErrorMessage(err),
    };
  }
}

export async function semanticStatus(): Promise<SemanticStatusDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserSemanticStatus();
    }
    return { ...DEFAULT_SEMANTIC_STATUS };
  }
  try {
    const res = await invoke<Partial<SemanticStatusDto>>('semantic_status');
    return {
      indexedNotes: typeof res?.indexedNotes === 'number' ? res.indexedNotes : 0,
      indexedChunks: typeof res?.indexedChunks === 'number' ? res.indexedChunks : 0,
      ...(typeof res?.lastIndexedAt === 'string' && res.lastIndexedAt.length > 0
        ? { lastIndexedAt: res.lastIndexedAt }
        : {}),
      vectorDim: typeof res?.vectorDim === 'number' ? res.vectorDim : 0,
      available: res?.available !== false,
      ...(typeof res?.engine === 'string' ? { engine: res.engine } : {}),
      ...(typeof res?.modelId === 'string' ? { modelId: res.modelId } : {}),
      ...(typeof res?.calibrated === 'boolean' ? { calibrated: res.calibrated } : {}),
      ...(typeof res?.modelDownloaded === 'boolean'
        ? { modelDownloaded: res.modelDownloaded }
        : {}),
      ...(typeof res?.runtimeAvailable === 'boolean'
        ? { runtimeAvailable: res.runtimeAvailable }
        : {}),
      ...(typeof res?.downloadStatus === 'string' ? { downloadStatus: res.downloadStatus } : {}),
      ...(typeof res?.downloadPercent === 'number'
        ? { downloadPercent: res.downloadPercent }
        : {}),
      ...(typeof res?.modelBytes === 'number' ? { modelBytes: res.modelBytes } : {}),
      ...(typeof res?.receivedBytes === 'number' ? { receivedBytes: res.receivedBytes } : {}),
    };
  } catch {
    return { ...DEFAULT_SEMANTIC_STATUS };
  }
}

export async function semanticReindex(): Promise<SemanticReindexResultDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserSemanticReindex();
    }
    return {
      ok: false,
      indexedNotes: 0,
      indexedChunks: 0,
      elapsedMs: 0,
      error: MEDIA_SEMANTIC_NATIVE_ONLY_MSG,
    };
  }
  try {
    const res = await invoke<Partial<SemanticReindexResultDto>>('semantic_reindex');
    return {
      ok: Boolean(res?.ok),
      indexedNotes: typeof res?.indexedNotes === 'number' ? res.indexedNotes : 0,
      indexedChunks: typeof res?.indexedChunks === 'number' ? res.indexedChunks : 0,
      elapsedMs: typeof res?.elapsedMs === 'number' ? res.elapsedMs : 0,
    };
  } catch (err) {
    return {
      ok: false,
      indexedNotes: 0,
      indexedChunks: 0,
      elapsedMs: 0,
      error: extractNativeErrorMessage(err),
    };
  }
}

export async function semanticSearch(
  query: string,
  limit?: number,
): Promise<SemanticSearchResultDto> {
  const trimmed = query.trim();
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserSemanticSearch(trimmed, limit);
    }
    return {
      query: trimmed,
      hits: [],
      indexedChunks: 0,
      error: MEDIA_SEMANTIC_NATIVE_ONLY_MSG,
    };
  }
  try {
    const args: Record<string, unknown> = { query: trimmed };
    if (typeof limit === 'number' && limit > 0) {
      args.limit = Math.floor(limit);
    }
    const res = await invoke<Partial<SemanticSearchResultDto>>('semantic_search', args);
    const hits: SemanticHitDto[] = Array.isArray(res?.hits)
      ? res.hits
          .filter((item): item is SemanticHitDto => Boolean(item && typeof item.pageId === 'string'))
          .map((item) => ({
            pageId: item.pageId,
            path: typeof item.path === 'string' ? item.path : item.pageId,
            title: typeof item.title === 'string' ? item.title : item.pageId,
            snippet: typeof item.snippet === 'string' ? item.snippet : '',
            score: typeof item.score === 'number' ? item.score : 0,
            semanticScore: typeof item.semanticScore === 'number' ? item.semanticScore : 0,
            lexicalScore: typeof item.lexicalScore === 'number' ? item.lexicalScore : 0,
          }))
      : [];
    return {
      query: typeof res?.query === 'string' ? res.query : trimmed,
      hits,
      indexedChunks: typeof res?.indexedChunks === 'number' ? res.indexedChunks : 0,
    };
  } catch (err) {
    return {
      query: trimmed,
      hits: [],
      indexedChunks: 0,
      error: extractNativeErrorMessage(err),
    };
  }
}

// =================================================================================================
// Native Reminder Scheduler, Sound Preview, Test Notifications & Android Channel Shortcuts
// =================================================================================================

export type AndroidNotificationChannelId = 'reminders' | 'alarms' | 'missed-alarms';

export type ReminderSoundKind = 'reminder' | 'alarm';

export interface MissedReminderDto {
  id: string;
  title: string;
  body: string;
  at: string;
  date: string;
  time: string;
  alarm: boolean;
  path: string;
  line: number;
}

export interface UpcomingReminderItemDto {
  id: string;
  title: string;
  body: string;
  date: string;
  time: string;
  alarm: boolean;
  path: string;
  line: number;
}

export interface RemindersStatusDto {
  backend: string;
  canShow: boolean;
  remindersEnabled: boolean;
  snoozeMinutes: number;
  alarmRingMinutes: number;
  notifyMissed: boolean;
  backgroundCheckMinutes: number;
  reminderSound: ReminderSoundConfig;
  alarmSound: ReminderSoundConfig;
  offeredSoundModes: ReminderSoundMode[];
  supportsSoundFiles: boolean;
  themeSounds: string[];
  hasSystemSoundPicker: boolean;
  hasSystemSoundSettings: boolean;
  upcomingCount: number;
  ringingCount: number;
  nextFireAt?: string | null;
  upcoming: UpcomingReminderItemDto[];
  missed: MissedReminderDto[];
}

export interface ReminderPreviewResultDto {
  ok: boolean;
  message: string;
}

export interface ReminderTestResultDto {
  ok: boolean;
  backend: string;
  message: string;
}

function normalizeSoundConfig(raw: Partial<ReminderSoundConfig> | null | undefined): ReminderSoundConfig {
  const mode: ReminderSoundMode =
    raw?.mode === 'custom' || raw?.mode === 'vibrate' || raw?.mode === 'silent'
      ? raw.mode
      : 'default';
  const uri = typeof raw?.uri === 'string' ? raw.uri.trim() : '';
  const title = typeof raw?.title === 'string' ? raw.title.trim() : '';
  return {
    mode: mode === 'custom' && !uri ? 'default' : mode,
    uri,
    title,
  };
}

function getBrowserNotificationPermission(): NotificationPermission | 'unsupported' {
  if (typeof window === 'undefined' || typeof Notification === 'undefined') {
    return 'unsupported';
  }
  return Notification.permission;
}

export function getBrowserNotificationState(): NotificationPermission | 'unsupported' {
  return getWebNotificationPermission();
}

export async function requestBrowserNotificationPermission(): Promise<
  NotificationPermission | 'unsupported'
> {
  return requestWebNotificationPermission();
}

let activeWebAudioCtx: AudioContext | null = null;

function playBrowserTone(alarm: boolean): boolean {
  if (typeof window === 'undefined') return false;
  const Ctor =
    window.AudioContext ??
    (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
  if (!Ctor) return false;
  try {
    if (activeWebAudioCtx) {
      void activeWebAudioCtx.close().catch(() => {});
      activeWebAudioCtx = null;
    }
    const ctx = new Ctor();
    activeWebAudioCtx = ctx;
    const now = ctx.currentTime;
    const notes = alarm ? [880, 1174.66, 880, 1174.66] : [659.25, 880];
    const step = alarm ? 0.16 : 0.14;
    notes.forEach((freq, idx) => {
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      osc.type = alarm ? 'triangle' : 'sine';
      osc.frequency.value = freq;
      gain.gain.setValueAtTime(0.001, now + idx * step);
      gain.gain.exponentialRampToValueAtTime(0.14, now + idx * step + 0.02);
      gain.gain.exponentialRampToValueAtTime(0.001, now + (idx + 1) * step - 0.01);
      osc.connect(gain);
      gain.connect(ctx.destination);
      osc.start(now + idx * step);
      osc.stop(now + (idx + 1) * step);
    });
    return true;
  } catch {
    return false;
  }
}

function buildBrowserRemindersStatus(
  settings?: Partial<AppSettingsSnapshot> | null,
  calendarItems?: CalendarItem[],
): RemindersStatusDto {
  const perm = getBrowserNotificationPermission();
  const nowMs = Date.now();
  const upcoming: UpcomingReminderItemDto[] = [];
  if (Array.isArray(calendarItems)) {
    for (const item of calendarItems) {
      if ((item.kind !== 'reminder' && item.kind !== 'alarm') || item.done || !item.time) {
        continue;
      }
      const at = parseLocalDateTimeMs(item.date, item.time);
      if (at === null || at <= nowMs) continue;
      upcoming.push({
        id: item.id,
        title: item.title,
        body: '',
        date: item.date,
        time: item.time,
        alarm: item.kind === 'alarm',
        path: item.pageId ?? '',
        line: 0,
      });
    }
    upcoming.sort((a, b) => `${a.date} ${a.time}`.localeCompare(`${b.date} ${b.time}`));
  }

  return {
    backend: perm === 'unsupported' ? 'none' : 'browser',
    canShow: perm === 'granted',
    remindersEnabled: settings?.remindersEnabled ?? true,
    snoozeMinutes: settings?.snoozeMinutes ?? 10,
    alarmRingMinutes: settings?.alarmRingMinutes ?? 10,
    notifyMissed: settings?.notifyMissed ?? true,
    backgroundCheckMinutes: settings?.backgroundCheckMinutes ?? 30,
    reminderSound: normalizeSoundConfig(settings?.reminderSound),
    alarmSound: normalizeSoundConfig(settings?.alarmSound),
    offeredSoundModes: ['default', 'silent'],
    supportsSoundFiles: false,
    themeSounds: [],
    hasSystemSoundPicker: false,
    hasSystemSoundSettings: false,
    upcomingCount: upcoming.length,
    ringingCount: 0,
    nextFireAt: upcoming[0] ? `${upcoming[0].date} ${upcoming[0].time}` : null,
    upcoming: upcoming.slice(0, 12),
    missed: [],
  };
}

function normalizeRemindersStatus(raw: Partial<RemindersStatusDto> | null | undefined): RemindersStatusDto {
  const validModes: ReminderSoundMode[] = Array.isArray(raw?.offeredSoundModes)
    ? raw.offeredSoundModes.filter(
        (m): m is ReminderSoundMode =>
          m === 'default' || m === 'custom' || m === 'vibrate' || m === 'silent',
      )
    : ['default', 'silent'];
  return {
    backend: typeof raw?.backend === 'string' ? raw.backend : 'none',
    canShow: Boolean(raw?.canShow),
    remindersEnabled: raw?.remindersEnabled ?? true,
    snoozeMinutes: typeof raw?.snoozeMinutes === 'number' ? raw.snoozeMinutes : 10,
    alarmRingMinutes: typeof raw?.alarmRingMinutes === 'number' ? raw.alarmRingMinutes : 10,
    notifyMissed: raw?.notifyMissed ?? true,
    backgroundCheckMinutes:
      typeof raw?.backgroundCheckMinutes === 'number' ? raw.backgroundCheckMinutes : 30,
    reminderSound: normalizeSoundConfig(raw?.reminderSound),
    alarmSound: normalizeSoundConfig(raw?.alarmSound),
    offeredSoundModes: validModes.length > 0 ? validModes : ['default', 'silent'],
    supportsSoundFiles: Boolean(raw?.supportsSoundFiles),
    themeSounds: Array.isArray(raw?.themeSounds)
      ? raw.themeSounds.filter((s): s is string => typeof s === 'string')
      : [],
    hasSystemSoundPicker: Boolean(raw?.hasSystemSoundPicker),
    hasSystemSoundSettings: Boolean(raw?.hasSystemSoundSettings),
    upcomingCount: typeof raw?.upcomingCount === 'number' ? raw.upcomingCount : 0,
    ringingCount: typeof raw?.ringingCount === 'number' ? raw.ringingCount : 0,
    nextFireAt: typeof raw?.nextFireAt === 'string' ? raw.nextFireAt : null,
    upcoming: Array.isArray(raw?.upcoming) ? raw.upcoming : [],
    missed: Array.isArray(raw?.missed) ? raw.missed : [],
  };
}

/**
 * Fetches live reminder scheduler status and platform sound capabilities (`reminders_status`).
 */
export async function getRemindersStatus(
  fallbackSettings?: Partial<AppSettingsSnapshot> | null,
  fallbackCalendarItems?: CalendarItem[],
): Promise<RemindersStatusDto> {
  if (!isTauriRuntime()) {
    return buildBrowserRemindersStatus(fallbackSettings, fallbackCalendarItems);
  }
  try {
    const raw = await invoke<Partial<RemindersStatusDto>>('reminders_status');
    return normalizeRemindersStatus(raw);
  } catch {
    return buildBrowserRemindersStatus(fallbackSettings, fallbackCalendarItems);
  }
}

/**
 * Plays a short sound preview for reminders or alarms (`reminders_preview_sound`).
 */
export async function previewReminderSound(
  kind: ReminderSoundKind,
  sound?: ReminderSoundConfig,
): Promise<ReminderPreviewResultDto> {
  if (!isTauriRuntime()) {
    if (sound?.mode === 'silent') {
      return { ok: true, message: 'Silent mode selected.' };
    }
    const played = playBrowserTone(kind === 'alarm');
    return {
      ok: played,
      message: played ? 'Preview played.' : 'Browser audio preview unavailable.',
    };
  }
  try {
    const res = await invoke<Partial<ReminderPreviewResultDto>>('reminders_preview_sound', {
      kind,
      sound: sound ?? null,
    });
    return {
      ok: Boolean(res?.ok),
      message: typeof res?.message === 'string' ? res.message : '',
    };
  } catch (err) {
    return {
      ok: false,
      message: extractNativeErrorMessage(err),
    };
  }
}

/**
 * Sends an immediate test reminder or test alarm notification (`reminders_send_test`).
 */
export async function sendTestReminderNotification(
  alarm = false,
): Promise<ReminderTestResultDto> {
  if (!isTauriRuntime()) {
    const perm = getBrowserNotificationPermission();
    if (perm === 'unsupported') {
      return {
        ok: false,
        backend: 'none',
        message: 'Browser notifications are not supported here.',
      };
    }
    const effective = perm === 'default' ? await requestBrowserNotificationPermission() : perm;
    if (effective !== 'granted') {
      return {
        ok: false,
        backend: 'browser',
        message: 'Browser notifications are not allowed for Brulion.',
      };
    }
    try {
      if (alarm) {
        playBrowserTone(true);
      }
      new Notification(alarm ? 'Brulion — Test alarm' : 'Brulion — Test reminder', {
        body: alarm
          ? 'This is how a Brulion alarm alerts in the browser.'
          : 'Browser notifications are working.',
      });
      return {
        ok: true,
        backend: 'browser',
        message: alarm ? 'Test alarm sent (browser).' : 'Test reminder sent (browser).',
      };
    } catch (err) {
      return {
        ok: false,
        backend: 'browser',
        message: extractNativeErrorMessage(err),
      };
    }
  }
  try {
    const res = await invoke<Partial<ReminderTestResultDto>>('reminders_send_test', {
      alarm,
    });
    return {
      ok: Boolean(res?.ok),
      backend: typeof res?.backend === 'string' ? res.backend : 'none',
      message: typeof res?.message === 'string' ? res.message : '',
    };
  } catch (err) {
    return {
      ok: false,
      backend: 'none',
      message: extractNativeErrorMessage(err),
    };
  }
}

/**
 * Dismisses one missed reminder by `id`, or clears all missed reminders when omitted
 * (`reminders_dismiss_missed`).
 */
export async function dismissMissedReminder(id?: string): Promise<RemindersStatusDto | null> {
  if (!isTauriRuntime()) {
    return null;
  }
  const raw = await invoke<Partial<RemindersStatusDto>>('reminders_dismiss_missed', {
    id: id ?? null,
  });
  return normalizeRemindersStatus(raw);
}

/**
 * Opens a native file dialog filtered to audio files for custom desktop reminder sounds.
 */
export async function pickReminderSoundFile(title?: string): Promise<string | null> {
  return pickImportFile({
    title: title ?? 'Choose sound file',
    filterName: 'Audio files',
    extensions: ['oga', 'ogg', 'wav', 'mp3', 'flac', 'm4a', 'opus'],
  });
}

/**
 * Opens Android 8+ system notification channel settings for `reminders`, `alarms`, or
 * `missed-alarms` (`plugin:brulion-android|open_notification_channel`).
 */
export async function openAndroidNotificationChannel(
  channel: AndroidNotificationChannelId,
): Promise<boolean> {
  if (!isTauriRuntime()) {
    return false;
  }
  try {
    await invoke<void>(`plugin:${ANDROID_PLUGIN_NAME}|open_notification_channel`, { channel });
    return true;
  } catch {
    return false;
  }
}

// ---------------------------------------------------------------------------
// Milestone 4B: Remote Publish Targets, Cloud Importers & Web Clipper
// ---------------------------------------------------------------------------

export type SavedPublishTargetKind = 'local' | 'git' | 'webdav';

export interface PublishTargetDto {
  id: string;
  name: string;
  kind: SavedPublishTargetKind;
  hostKind: GitHostKind;
  apiBase: string;
  owner: string;
  repo: string;
  branch: string;
  subpath: string;
  hasToken: boolean;
  customUrl: string;
  davUrl: string;
  remotePath: string;
  username: string;
  hasPassword: boolean;
  nextcloudShare: boolean;
  hasSharePassword: boolean;
  shareExpiry: string;
  localPath: string;
  lastPublishedAt?: string | null;
  lastUrl?: string | null;
  lastShareUrl?: string | null;
  lastStatus: string;
  lastError?: string | null;
}

export interface PublishTargetSaveRequest {
  id?: string;
  name?: string;
  kind: SavedPublishTargetKind;
  hostKind?: GitHostKind;
  apiBase?: string;
  owner?: string;
  repo?: string;
  branch?: string;
  subpath?: string;
  token?: string;
  customUrl?: string;
  davUrl?: string;
  remotePath?: string;
  username?: string;
  password?: string;
  nextcloudShare?: boolean;
  sharePassword?: string;
  shareExpiry?: string;
  localPath?: string;
}

export interface PublishTargetTestResult {
  ok: boolean;
  message: string;
  isNextcloud: boolean;
}

export interface PublishTargetRunRequest {
  targetId: string;
  scope: PublishScopeKind;
  pageId?: string;
  tag?: string;
  siteTitle: string;
  includeAttachments: boolean;
  password?: string;
  passwordHint?: string;
  force?: boolean;
}

export interface PublishTargetRunResult {
  ok: boolean;
  targetId: string;
  url: string;
  shareUrl?: string;
  filesWritten: number;
  uploaded: number;
  updated: number;
  deleted: number;
  unchanged: number;
  conflicts: number;
  protected: boolean;
  excludedCount: number;
  warnings: string[];
  error?: string;
}

export interface MsAuthStartRequest {
  clientId: string;
  authority?: string;
  scope?: string;
}

export interface MsAuthStartResult {
  sessionId: string;
  userCode: string;
  verificationUri: string;
  expiresInSeconds: number;
  intervalSeconds: number;
}

export interface MsAuthPollResult {
  status: 'pending' | 'signed_in' | 'expired' | 'declined' | 'error';
  account?: string;
  message?: string;
  expiresInSeconds: number;
}

export interface CloudOneNoteNotebookDto {
  id: string;
  name: string;
}

export interface CloudVerifyResult {
  ok: boolean;
  message: string;
}

export interface CloudAirtableBaseDto {
  id: string;
  name: string;
}

export interface CloudAirtableTableDto {
  id: string;
  name: string;
  fields: number;
}

export interface ClipperBrowserStatusDto {
  id: string;
  name: string;
  family: string;
  detected: boolean;
  connected: boolean;
  manifestPath: string;
  programPath: string;
  error?: string;
}

export interface PersistedClipperConfig {
  destination: 'new-page' | 'journal' | 'heading';
  folder: string;
  heading: string;
  template: 'brulion' | 'obsidian' | 'joplin' | 'link';
  downloadImages: boolean;
  extraChromeIds: string[];
}

export interface ClipperStatusDto {
  supported: boolean;
  isNixOs: boolean;
  programPath: string;
  browsers: ClipperBrowserStatusDto[];
  config: PersistedClipperConfig;
}

export interface ClipperPreviewResult {
  ok: boolean;
  targetPath: string;
  title: string;
  markdown: string;
  warnings: string[];
}

export const DEFAULT_CLIPPER_CONFIG: PersistedClipperConfig = {
  destination: 'new-page',
  folder: 'Clippings',
  heading: '',
  template: 'brulion',
  downloadImages: true,
  extraChromeIds: [],
};

export async function publishListTargets(): Promise<PublishTargetDto[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  try {
    const res = await invoke<PublishTargetDto[]>('publish_list_targets');
    return Array.isArray(res) ? res : [];
  } catch {
    return [];
  }
}

export async function publishSaveTarget(
  request: PublishTargetSaveRequest,
): Promise<PublishTargetDto> {
  if (!isTauriRuntime()) {
    throw new Error('Remote publish targets require the desktop app.');
  }
  return invoke<PublishTargetDto>('publish_save_target', { request });
}

export async function publishDeleteTarget(targetId: string): Promise<boolean> {
  if (!isTauriRuntime()) {
    return false;
  }
  return invoke<boolean>('publish_delete_target', { targetId });
}

export async function publishTestTarget(
  request: PublishTargetSaveRequest,
): Promise<PublishTargetTestResult> {
  if (!isTauriRuntime()) {
    return { ok: false, message: 'Remote targets require the desktop app.', isNextcloud: false };
  }
  return invoke<PublishTargetTestResult>('publish_test_target', { request });
}

export async function publishRunTarget(
  request: PublishTargetRunRequest,
): Promise<PublishTargetRunResult> {
  if (!isTauriRuntime()) {
    throw new Error('Remote publish targets require the desktop app.');
  }
  return invoke<PublishTargetRunResult>('publish_run_target', { request });
}

export async function publishUnpublishTarget(
  targetId: string,
  force?: boolean,
): Promise<PublishTargetRunResult> {
  if (!isTauriRuntime()) {
    throw new Error('Remote publish targets require the desktop app.');
  }
  return invoke<PublishTargetRunResult>('publish_unpublish_target', {
    targetId,
    force: force ?? false,
  });
}

export async function cloudMsTodoStartAuth(
  request: MsAuthStartRequest,
): Promise<MsAuthStartResult> {
  if (!isTauriRuntime()) {
    throw new Error('Cloud sign-in requires the desktop or Android app.');
  }
  return invoke<MsAuthStartResult>('cloud_mstodo_start_auth', { request });
}

export async function cloudMsTodoPollAuth(sessionId: string): Promise<MsAuthPollResult> {
  if (!isTauriRuntime()) {
    throw new Error('Cloud sign-in requires the desktop or Android app.');
  }
  return invoke<MsAuthPollResult>('cloud_mstodo_poll_auth', { sessionId });
}

export async function cloudMsTodoCancelAuth(sessionId: string): Promise<boolean> {
  if (!isTauriRuntime()) {
    return false;
  }
  try {
    return await invoke<boolean>('cloud_mstodo_cancel_auth', { sessionId });
  } catch {
    return false;
  }
}

export async function cloudMsTodoImport(request: {
  sessionId: string;
  targetFolder?: string;
  dryRun?: boolean;
}): Promise<ImportRunResult> {
  if (!isTauriRuntime()) {
    throw new Error('Cloud import requires the desktop or Android app.');
  }
  return invoke<ImportRunResult>('cloud_mstodo_import', { request });
}

export async function cloudOneNoteListNotebooks(
  sessionId: string,
): Promise<CloudOneNoteNotebookDto[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  const res = await invoke<CloudOneNoteNotebookDto[]>('cloud_onenote_list_notebooks', {
    sessionId,
  });
  return Array.isArray(res) ? res : [];
}

export async function cloudOneNoteImport(request: {
  sessionId: string;
  notebookIds: string[];
  targetFolder?: string;
  dryRun?: boolean;
}): Promise<ImportRunResult> {
  if (!isTauriRuntime()) {
    throw new Error('Cloud import requires the desktop or Android app.');
  }
  return invoke<ImportRunResult>('cloud_onenote_import', { request });
}

export async function cloudTodoistVerify(token: string): Promise<CloudVerifyResult> {
  if (!isTauriRuntime()) {
    return { ok: false, message: 'Cloud import requires the desktop or Android app.' };
  }
  return invoke<CloudVerifyResult>('cloud_todoist_verify', { request: { token } });
}

export async function cloudTodoistImport(request: {
  token: string;
  targetFolder?: string;
  dryRun?: boolean;
}): Promise<ImportRunResult> {
  if (!isTauriRuntime()) {
    throw new Error('Cloud import requires the desktop or Android app.');
  }
  return invoke<ImportRunResult>('cloud_todoist_import', { request });
}

export async function cloudAirtableListBases(token: string): Promise<CloudAirtableBaseDto[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  const res = await invoke<CloudAirtableBaseDto[]>('cloud_airtable_list_bases', {
    request: { token },
  });
  return Array.isArray(res) ? res : [];
}

export async function cloudAirtableListTables(
  token: string,
  baseId: string,
): Promise<CloudAirtableTableDto[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  const res = await invoke<CloudAirtableTableDto[]>('cloud_airtable_list_tables', {
    request: { token, baseId },
  });
  return Array.isArray(res) ? res : [];
}

export async function cloudAirtableImport(request: {
  token: string;
  baseId: string;
  baseName?: string;
  tableIds?: string[];
  targetFolder?: string;
  dryRun?: boolean;
}): Promise<ImportRunResult> {
  if (!isTauriRuntime()) {
    throw new Error('Cloud import requires the desktop or Android app.');
  }
  return invoke<ImportRunResult>('cloud_airtable_import', { request });
}

export async function clipperGetStatus(): Promise<ClipperStatusDto> {
  if (!isTauriRuntime()) {
    return {
      supported: false,
      isNixOs: false,
      programPath: '',
      browsers: [],
      config: { ...DEFAULT_CLIPPER_CONFIG },
    };
  }
  return invoke<ClipperStatusDto>('clipper_get_status');
}

export async function clipperInstallHost(
  browsers: string[],
  extraChromeIds?: string[],
): Promise<ClipperStatusDto> {
  if (!isTauriRuntime()) {
    throw new Error('Web Clipper host installation requires the desktop app.');
  }
  return invoke<ClipperStatusDto>('clipper_install_host', {
    request: { browsers, extraChromeIds },
  });
}

export async function clipperUninstallHost(browsers: string[]): Promise<ClipperStatusDto> {
  if (!isTauriRuntime()) {
    throw new Error('Web Clipper host removal requires the desktop app.');
  }
  return invoke<ClipperStatusDto>('clipper_uninstall_host', { browsers });
}

export async function clipperSaveConfig(
  config: PersistedClipperConfig,
): Promise<PersistedClipperConfig> {
  if (!isTauriRuntime()) {
    return config;
  }
  return invoke<PersistedClipperConfig>('clipper_save_config', { config });
}

export async function clipperPreviewClip(request: {
  url: string;
  html?: string;
  title?: string;
  config?: PersistedClipperConfig;
}): Promise<ClipperPreviewResult> {
  if (!isTauriRuntime()) {
    throw new Error('Web Clipper test requires the desktop app.');
  }
  return invoke<ClipperPreviewResult>('clipper_preview_clip', { request });
}

// ---------------------------------------------------------------------------
// Milestone 5: Diagnostics (`brulion-log`/`brulion-app-diag`), Desktop Platform,
// Deep Links (`brulion://`), Multi-Window, Updates (`brulion-appupdate`), & IPC
// ---------------------------------------------------------------------------

export type TrayClickAction = 'show' | 'calendar' | 'capture';

export interface DiagLogEntryDto {
  seq: number;
  timestamp: string;
  timeMs: number;
  level: 'debug' | 'info' | 'warning' | 'error' | 'fatal' | string;
  category: string;
  group: string;
  message: string;
  repeat: number;
  earlier: boolean;
}

export interface DiagGetLogsRequest {
  category?: string;
  minLevel?: string;
  search?: string;
  includeEarlier?: boolean;
  limit?: number;
}

export interface DiagLogsSnapshotDto {
  entries: DiagLogEntryDto[];
  problemCount: number;
  totalCount: number;
  hasEarlier: boolean;
  detailed: boolean;
  logDir: string;
  categories: string[];
}

export interface DiagExportResultDto {
  ok: boolean;
  text: string;
  fileName: string;
  savedPath?: string;
  truncated: boolean;
}

export interface DeepLinkActionDto {
  rawUrl: string;
  kind: 'open' | 'today' | 'new' | 'capture' | 'pair' | 'navigate' | string;
  path?: string;
  page?: string;
  title?: string;
  folder?: string;
  content?: string;
  text?: string;
  target?: string;
  code?: string;
  host?: string;
  destination?: string;
  /**
   * The number of a link the app also keeps for a page that was not listening yet
   * (`desktopTakePendingDeepLinks`), so that a page which hears it and takes it acts once;
   * 0 or absent: a link that is only emitted.
   */
  seq?: number;
}

export interface DesktopSettingsDto {
  startAtLogin: boolean;
  closeToTray: boolean;
  trayClick: TrayClickAction;
  globalCaptureShortcut: string;
  shortcutRegistered: boolean;
  shortcutError?: string;
  remoteControl: boolean;
  checkUpdates: boolean;
  dismissedUpdateVersion: string;
  detailedLog: boolean;
  onboardingCompleted: boolean;
  trayLanguage: string;
  appVersion: string;
  sourceUrl: string;
  licenseUrl: string;
  defaultShortcut: string;
}

export interface DesktopSettingsPatch {
  startAtLogin?: boolean;
  closeToTray?: boolean;
  trayClick?: TrayClickAction;
  globalCaptureShortcut?: string;
  remoteControl?: boolean;
  checkUpdates?: boolean;
  dismissedUpdateVersion?: string;
  detailedLog?: boolean;
  onboardingCompleted?: boolean;
  trayLanguage?: string;
}

export interface AppUpdateStatusDto {
  currentVersion: string;
  latestVersion: string;
  updateAvailable: boolean;
  releaseUrl: string;
  dismissedVersion: string;
  checkedAt: string;
  error?: string;
}

export interface IpcStatusDto {
  enabled: boolean;
  running: boolean;
  startedByFlag: boolean;
  instanceKey: string;
  socketPath: string;
  platform: string;
  protocolVersion: number;
  error?: string;
}

export interface IpcUiRequestPayload {
  reqId: number;
  method: string;
  params: Record<string, unknown>;
}

export interface IpcUiReplyPayload {
  reqId: number;
  ok: boolean;
  result?: unknown;
  errorCode?: string;
  errorMessage?: string;
  /** What the control protocol's error carries as `details` (the item, the selector, …). */
  errorDetails?: Record<string, unknown>;
}

export interface IpcActionTarget {
  destination?: string;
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
  extensionId?: string;
  viewId?: string;
  line?: number;
  heading?: string;
  query?: string;
}

export interface IpcActionPayload {
  action: string;
  destination?: string;
  path?: string;
  id?: string;
  side?: boolean;
  target?: IpcActionTarget;
  params?: Record<string, unknown>;
  /**
   * The number of an `open` or `navigate` the app also keeps for a page that was not listening
   * yet (`ipcTakePendingActions`), so that a page which hears it and takes it acts once;
   * 0 or absent: an action that is only emitted.
   */
  seq?: number;
}

const DIAG_CATEGORIES = ['sync', 'net', 'vault', 'index', 'reminders', 'io', 'app', 'system'];
const WEB_DESKTOP_SETTINGS_KEY = 'brulion.desktopSettings.v1';

// In-memory browser/WASM diagnostic ring fallback so LogsView works outside Tauri too.
let webDiagSeq = 1;
let webDiagDetailed = false;
const webDiagEntries: DiagLogEntryDto[] = [];

export const DEFAULT_DESKTOP_SETTINGS: DesktopSettingsDto = {
  startAtLogin: false,
  closeToTray: true,
  trayClick: 'show',
  globalCaptureShortcut: 'CommandOrControl+Shift+Space',
  shortcutRegistered: false,
  remoteControl: false,
  checkUpdates: true,
  dismissedUpdateVersion: '',
  detailedLog: false,
  onboardingCompleted: false,
  trayLanguage: '',
  appVersion: '0.54.0',
  sourceUrl: 'https://github.com/janusz-bit/brulion',
  licenseUrl: 'https://github.com/janusz-bit/brulion/blob/main/LICENSE',
  defaultShortcut: 'CommandOrControl+Shift+Space',
};

function loadWebDesktopSettings(): DesktopSettingsDto {
  try {
    const raw = localStorage.getItem(WEB_DESKTOP_SETTINGS_KEY);
    if (raw) {
      const parsed = JSON.parse(raw) as Partial<DesktopSettingsDto>;
      return { ...DEFAULT_DESKTOP_SETTINGS, ...parsed };
    }
  } catch {
    // ignore storage errors
  }
  return { ...DEFAULT_DESKTOP_SETTINGS, closeToTray: getStoredCloseToTray() };
}

function saveWebDesktopSettings(next: DesktopSettingsDto): void {
  try {
    localStorage.setItem(WEB_DESKTOP_SETTINGS_KEY, JSON.stringify(next));
  } catch {
    // ignore storage errors
  }
}

export async function diagGetLogs(request?: DiagGetLogsRequest): Promise<DiagLogsSnapshotDto> {
  if (!isTauriRuntime()) {
    const cat = request?.category?.trim().toLowerCase();
    const min = request?.minLevel?.trim().toLowerCase();
    const q = request?.search?.trim().toLowerCase();
    const levelRank = (lvl: string) =>
      lvl === 'debug' ? 0 : lvl === 'info' ? 1 : lvl === 'warning' ? 2 : 3;
    const minRank = min && min !== 'all' ? levelRank(min) : 0;
    const filtered = webDiagEntries.filter((e) => {
      if (cat && cat !== 'all' && e.group !== cat && e.category !== cat) return false;
      if (levelRank(e.level) < minRank) return false;
      if (q && !e.message.toLowerCase().includes(q) && !e.category.toLowerCase().includes(q)) {
        return false;
      }
      return true;
    });
    const problemCount = webDiagEntries.filter(
      (e) => e.level === 'warning' || e.level === 'error' || e.level === 'fatal',
    ).length;
    return {
      entries: filtered.slice(-(request?.limit ?? 500)),
      problemCount,
      totalCount: webDiagEntries.length,
      hasEarlier: false,
      detailed: webDiagDetailed,
      logDir: '',
      categories: [...DIAG_CATEGORIES],
    };
  }
  const res = await invoke<Partial<DiagLogsSnapshotDto>>('diag_get_logs', { request });
  return {
    entries: Array.isArray(res?.entries) ? res.entries : [],
    problemCount: typeof res?.problemCount === 'number' ? res.problemCount : 0,
    totalCount: typeof res?.totalCount === 'number' ? res.totalCount : 0,
    hasEarlier: Boolean(res?.hasEarlier),
    detailed: Boolean(res?.detailed),
    logDir: typeof res?.logDir === 'string' ? res.logDir : '',
    categories: Array.isArray(res?.categories) ? res.categories : [...DIAG_CATEGORIES],
  };
}

export async function diagSetDetailed(enabled: boolean): Promise<DiagLogsSnapshotDto> {
  if (!isTauriRuntime()) {
    webDiagDetailed = enabled;
    return diagGetLogs();
  }
  return invoke<DiagLogsSnapshotDto>('diag_set_detailed', { enabled });
}

export async function diagClearLogs(): Promise<DiagLogsSnapshotDto> {
  if (!isTauriRuntime()) {
    webDiagEntries.length = 0;
    return diagGetLogs();
  }
  return invoke<DiagLogsSnapshotDto>('diag_clear_logs');
}

export async function diagExportLogs(request?: {
  destinationPath?: string;
  forClipboard?: boolean;
}): Promise<DiagExportResultDto> {
  if (!isTauriRuntime()) {
    const lines = webDiagEntries.map(
      (e) => `${e.timestamp} [${e.level.toUpperCase()}] ${e.category}: ${e.message}`,
    );
    const text = `Brulion — event log\n----\n${lines.join('\n')}\n`;
    return {
      ok: true,
      text,
      fileName: `brulion-log-${new Date().toISOString().slice(0, 10)}.txt`,
      truncated: false,
    };
  }
  return invoke<DiagExportResultDto>('diag_export_logs', { request });
}

export async function diagLogEvent(
  category: string,
  level: 'debug' | 'info' | 'warning' | 'error',
  message: string,
): Promise<void> {
  if (!isTauriRuntime()) {
    const now = Date.now();
    const grp = DIAG_CATEGORIES.includes(category) ? category : 'app';
    webDiagEntries.push({
      seq: webDiagSeq++,
      timestamp: new Date(now).toISOString().replace('T', ' ').slice(0, 23),
      timeMs: now,
      level,
      category: category.includes('.') ? category : `brulion.${grp}`,
      group: grp,
      message,
      repeat: 1,
      earlier: false,
    });
    if (webDiagEntries.length > 1000) webDiagEntries.shift();
    return;
  }
  try {
    await invoke<void>('diag_log_event', { request: { category, level, message } });
  } catch {
    // non-fatal
  }
}

export async function desktopGetSettings(): Promise<DesktopSettingsDto> {
  if (!isTauriRuntime()) {
    return loadWebDesktopSettings();
  }
  const res = await invoke<Partial<DesktopSettingsDto>>('desktop_get_settings');
  return { ...DEFAULT_DESKTOP_SETTINGS, ...res };
}

export async function desktopSaveSettings(
  patch: DesktopSettingsPatch,
): Promise<DesktopSettingsDto> {
  if (!isTauriRuntime()) {
    const next: DesktopSettingsDto = { ...loadWebDesktopSettings(), ...patch };
    saveWebDesktopSettings(next);
    if (typeof patch.closeToTray === 'boolean') {
      await setCloseToTray(patch.closeToTray);
    }
    return next;
  }
  const res = await invoke<Partial<DesktopSettingsDto>>('desktop_save_settings', { patch });
  return { ...DEFAULT_DESKTOP_SETTINGS, ...res };
}

export async function desktopTakePendingDeepLinks(): Promise<DeepLinkActionDto[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  try {
    const res = await invoke<DeepLinkActionDto[]>('desktop_take_pending_deep_links');
    return Array.isArray(res) ? res : [];
  } catch {
    return [];
  }
}

export async function desktopOpenPageWindow(pageId: string, title?: string): Promise<string> {
  if (!isTauriRuntime()) {
    throw new Error('Separate OS windows require the desktop app.');
  }
  return invoke<string>('desktop_open_page_window', { pageId, title });
}

export async function desktopOpenQuickCapture(initialText?: string): Promise<void> {
  if (!isTauriRuntime()) {
    return;
  }
  await invoke<void>('desktop_open_quick_capture', { initialText });
}

export async function desktopOpenTrayCalendar(): Promise<void> {
  if (!isTauriRuntime()) {
    return;
  }
  await invoke<void>('desktop_open_tray_calendar');
}

export async function desktopReturnToMain(
  pageId?: string,
  closeWindowLabel?: string,
): Promise<void> {
  if (!isTauriRuntime()) {
    return;
  }
  await invoke<void>('desktop_return_to_main', { pageId, closeWindowLabel });
}

/**
 * The note's own window that calls it was asked to close, and asks the user first: the shell waits
 * for them, and not only as long as for a page that does not answer.
 */
export async function windowHold(): Promise<void> {
  if (!isTauriRuntime()) {
    return;
  }
  await invoke<void>('window_hold');
}

/** What the app notes when the page's process ended and it loaded the page again. */
export interface WebviewRecoveryNoticeDto {
  /** `memory`: the WebView ended the process for the memory it took; `crashed`: anything else. */
  reason: 'crashed' | 'memory';
  /** How many times the page was loaded again since it last asked. */
  times: number;
}

/**
 * What to tell the user after the app loaded this page again because its process had ended
 * (`src-tauri/src/webview_recovery.rs`), or `null` when it had not. The app gives it once.
 */
export async function takeWebviewRecoveryNotice(): Promise<WebviewRecoveryNoticeDto | null> {
  if (!isTauriRuntime()) {
    return null;
  }
  try {
    const res = await invoke<Partial<WebviewRecoveryNoticeDto> | null>('webview_recovery_take');
    if (!res) {
      return null;
    }
    const times = Number(res.times);
    return {
      reason: res.reason === 'memory' ? 'memory' : 'crashed',
      times: Number.isFinite(times) && times >= 1 ? Math.floor(times) : 1,
    };
  } catch {
    return null;
  }
}

export async function appCheckUpdate(): Promise<AppUpdateStatusDto> {
  if (!isTauriRuntime()) {
    const cfg = loadWebDesktopSettings();
    return {
      currentVersion: cfg.appVersion,
      latestVersion: cfg.appVersion,
      updateAvailable: false,
      releaseUrl: `${cfg.sourceUrl}/releases`,
      dismissedVersion: cfg.dismissedUpdateVersion,
      checkedAt: new Date().toISOString(),
    };
  }
  return invoke<AppUpdateStatusDto>('app_check_update');
}

export async function appDismissUpdate(version: string): Promise<DesktopSettingsDto> {
  if (!isTauriRuntime()) {
    return desktopSaveSettings({ dismissedUpdateVersion: version });
  }
  const res = await invoke<Partial<DesktopSettingsDto>>('app_dismiss_update', { version });
  return { ...DEFAULT_DESKTOP_SETTINGS, ...res };
}

export async function ipcGetStatus(): Promise<IpcStatusDto> {
  if (!isTauriRuntime()) {
    return {
      enabled: false,
      running: false,
      startedByFlag: false,
      instanceKey: '',
      socketPath: '',
      platform: 'web',
      protocolVersion: 1,
    };
  }
  const res = await invoke<Partial<IpcStatusDto>>('ipc_get_status');
  return {
    enabled: Boolean(res?.enabled),
    running: Boolean(res?.running),
    startedByFlag: Boolean(res?.startedByFlag),
    instanceKey: typeof res?.instanceKey === 'string' ? res.instanceKey : '',
    socketPath: typeof res?.socketPath === 'string' ? res.socketPath : '',
    platform: typeof res?.platform === 'string' ? res.platform : 'desktop',
    protocolVersion: typeof res?.protocolVersion === 'number' ? res.protocolVersion : 1,
    error: typeof res?.error === 'string' ? res.error : undefined,
  };
}

export async function ipcSetEnabled(enabled: boolean): Promise<IpcStatusDto> {
  if (!isTauriRuntime()) {
    return ipcGetStatus();
  }
  return invoke<IpcStatusDto>('ipc_set_enabled', { enabled });
}

export async function ipcUiReply(reply: IpcUiReplyPayload): Promise<void> {
  if (!isTauriRuntime()) return;
  try {
    await invoke<void>('ipc_ui_reply', { reply });
  } catch {
    // non-fatal
  }
}

/**
 * The control socket's `open` and `navigate` the app kept for the page (it may not have been
 * listening when they were emitted), oldest first; the app keeps them no longer.
 */
export async function ipcTakePendingActions(): Promise<IpcActionPayload[]> {
  if (!isTauriRuntime()) return [];
  try {
    const res = await invoke<IpcActionPayload[]>('ipc_take_pending_actions');
    return Array.isArray(res) ? res : [];
  } catch {
    return [];
  }
}

export interface IpcLiveUiStatePayload {
  destination: string;
  pageId: string;
  pageTitle: string;
  focused: boolean;
  sidePanel?: boolean;
  width?: number;
  height?: number;
  touch?: boolean;
  date?: string;
  tag?: string;
  extensionId?: string;
  viewId?: string;
}

export async function ipcReportUiState(state: IpcLiveUiStatePayload): Promise<void> {
  if (!isTauriRuntime()) return;
  try {
    await invoke<void>('ipc_report_ui_state', { state });
  } catch {
    // non-fatal
  }
}

export function subscribeDeepLink(cb: (action: DeepLinkActionDto) => void): () => void {
  if (!isTauriRuntime()) return () => {};
  let unlisten: UnlistenFn | null = null;
  let cancelled = false;
  void listen<DeepLinkActionDto>('brulion://deep-link', (ev) => {
    if (!cancelled && ev.payload) cb(ev.payload);
  })
    .then((fn) => {
      if (cancelled) safeUnlisten(fn);
      else unlisten = fn;
    })
    .catch(() => {
      // Ignore event plugin errors outside a full Tauri webview.
    });
  return () => {
    cancelled = true;
    const current = unlisten;
    unlisten = null;
    safeUnlisten(current);
  };
}

export function subscribeTrayAction(cb: (payload: { action: string }) => void): () => void {
  if (!isTauriRuntime()) return () => {};
  let unlisten: UnlistenFn | null = null;
  let cancelled = false;
  void listen<{ action: string }>('brulion://tray-action', (ev) => {
    if (!cancelled && ev.payload) cb(ev.payload);
  })
    .then((fn) => {
      if (cancelled) safeUnlisten(fn);
      else unlisten = fn;
    })
    .catch(() => {
      // Ignore event plugin errors outside a full Tauri webview.
    });
  return () => {
    cancelled = true;
    const current = unlisten;
    unlisten = null;
    safeUnlisten(current);
  };
}

export function subscribeIpcUiRequest(cb: (payload: IpcUiRequestPayload) => void): () => void {
  if (!isTauriRuntime()) return () => {};
  let unlisten: UnlistenFn | null = null;
  let cancelled = false;
  void listen<IpcUiRequestPayload>('brulion://ipc-ui-request', (ev) => {
    if (!cancelled && ev.payload) cb(ev.payload);
  })
    .then((fn) => {
      if (cancelled) safeUnlisten(fn);
      else unlisten = fn;
    })
    .catch(() => {
      // Ignore event plugin errors outside a full Tauri webview.
    });
  return () => {
    cancelled = true;
    const current = unlisten;
    unlisten = null;
    safeUnlisten(current);
  };
}

export function subscribeIpcAction(cb: (payload: IpcActionPayload) => void): () => void {
  if (!isTauriRuntime()) return () => {};
  let unlisten: UnlistenFn | null = null;
  let cancelled = false;
  void listen<IpcActionPayload>('brulion://ipc-action', (ev) => {
    if (!cancelled && ev.payload) cb(ev.payload);
  })
    .then((fn) => {
      if (cancelled) safeUnlisten(fn);
      else unlisten = fn;
    })
    .catch(() => {
      // Ignore event plugin errors outside a full Tauri webview.
    });
  return () => {
    cancelled = true;
    const current = unlisten;
    unlisten = null;
    safeUnlisten(current);
  };
}

// ---------------------------------------------------------------------------
// Milestone 6A: In-Editor AI Writing Assistant (`brulion-writing` + `brulion-ai`)
// ---------------------------------------------------------------------------

export type AiWritingMode = 'rewrite' | 'continue' | 'summarize';

export interface AiWritingArgs {
  action: AiWritingMode;
  preset?: string;
  instruction?: string;
  targetLanguage?: string;
  text: string;
  before?: string;
  after?: string;
  page?: string;
  inline?: boolean;
}

export interface AiWritingDiffChunkDto {
  kind: 'same' | 'removed' | 'added';
  text: string;
}

export interface AiWritingResultDto {
  ok: boolean;
  configured: boolean;
  result: string;
  /** What "Replace" writes in place of the text (`brulion_writing::replacement`, worked out in
   *  Rust): the text and a continuation joined by the note's rules, or the result with the
   *  text's own blanks. */
  replacement: string;
  diff: AiWritingDiffChunkDto[];
  model: string;
  /** Why it failed: a code of [`WRITING_ERROR_CODES`] (the window words it in the interface's
   *  language), or the provider's own message. */
  error?: string;
  /** The model stopped at its length limit: the text may be incomplete. */
  cutOff?: boolean;
}

/** The errors of the writing help that are codes, not texts: the dialog words each in the
 *  interface's language (`writingError_<code>`). */
export const WRITING_ERROR_CODES = [
  'not_configured',
  'not_available',
  'notebook_not_open',
  'provider_no_answer',
  'empty_answer',
  'refused',
  'timeout',
  'aborted',
] as const;
export type WritingErrorCode = (typeof WRITING_ERROR_CODES)[number];

export function isWritingErrorCode(error: string | undefined): error is WritingErrorCode {
  return (WRITING_ERROR_CODES as readonly string[]).includes(error ?? '');
}

/**
 * Runs the writing help. `options.signal` ends the request in the browser edition; the desktop
 * app's command runs to its end (its stop is the window's: the answer is dropped when it comes).
 */
export async function aiWritingRun(
  args: AiWritingArgs,
  options?: { signal?: AbortSignal },
): Promise<AiWritingResultDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      // The browser edition asks the provider itself, with the prompt Rust builds
      // (`writing.request`, `writing.finish`: `brulion-writing`, as the desktop app's command).
      return (await loadBrowserParity()).browserWritingRun(args, options?.signal);
    }
    // Neither the desktop app nor the browser edition: nothing here can ask a model, and nothing
    // may look as if it had.
    return {
      ok: false,
      configured: true,
      result: '',
      replacement: '',
      diff: [],
      model: '',
      error: 'not_available',
    };
  }
  return invoke<AiWritingResultDto>('ai_writing_run', { args });
}

// ============================================================================
// Milestone 8: Android Platform Parity (`plugin:brulion-android|*`)
// ============================================================================

export interface AndroidPublishWidgetSnapshotResult {
  updated: boolean;
  tasksWidgets: number;
  calendarWidgets: number;
  notesWidgets: number;
}

/** What the widgets queued for one notebook; entries stay on the device until acknowledged. */
export interface AndroidWidgetInboxPayload {
  /** JSON array of quick-add entries (`WidgetInbox.kt`). */
  actionsJson: string;
  /** Tasks checked off in the Tasks widget (`DoneQueue.kt`). */
  doneItems: WidgetDoneItem[];
  pendingCount: number;
}

export interface AndroidWidgetStatus {
  tasksCount: number;
  calendarCount: number;
  notesCount: number;
  pendingInbox: number;
  lastPublishedAt?: string;
}

export interface AndroidSharedFileDto {
  path?: string;
  name?: string;
  mime?: string;
  size: number;
  error?: string;
}

export interface AndroidSharePayload {
  subject?: string;
  text?: string;
  dir?: string;
  sourceApp?: string;
  files?: AndroidSharedFileDto[];
}

export interface AndroidRefreshShortcutsArgs {
  todayLabel?: string;
  noteLabel?: string;
  taskLabel?: string;
  searchLabel?: string;
  /**
   * The in-app language (`en`, `pl`, `de`). The plugin keeps it for the native texts it shows
   * while the page is not running: notifications, alarms, toasts (`AppLanguage.kt`).
   */
  language?: string;
}

export type AndroidBiometricCode =
  | 'cancelled'
  | 'failed'
  | 'lockout'
  | 'lockout_permanent'
  | 'unavailable';

export interface AndroidBiometricAuthResult {
  ok: boolean;
  error?: string;
  code?: AndroidBiometricCode;
}

export interface AndroidBackgroundCheckStatus {
  scheduled: boolean;
  lastRunAt?: string;
  lastResult?: string;
}

export interface AndroidBackgroundCheckRunResult {
  ok: boolean;
  ranAt: string;
  summary: string;
}

export interface AndroidSafTreeResult {
  uri?: string;
  displayName?: string;
  cancelled: boolean;
}

export interface AndroidSafSyncFolderResult {
  copiedToLocal: number;
  copiedToTree: number;
  deleted: number;
  syncedAt: string;
  error?: string;
}

export interface AndroidPickRingtoneResult {
  mode: 'default' | 'custom' | 'vibrate' | 'silent';
  uri: string;
  title: string;
  cancelled: boolean;
}

export interface AndroidOpenWithResult {
  status: 'started' | 'copying' | 'no_app' | 'failed';
}

export interface AndroidCaptureCameraResult {
  path?: string;
  cancelled: boolean;
}

export interface AndroidEncodeAudioResult {
  ok: boolean;
  error?: string;
}

export function parseAndroidSharePayload(rawJson: string | null | undefined): AndroidSharePayload | null {
  if (!rawJson || !rawJson.trim()) return null;
  try {
    const parsed = JSON.parse(rawJson) as Record<string, unknown>;
    if (!parsed || typeof parsed !== 'object') return null;
    const filesRaw = Array.isArray(parsed.files) ? parsed.files : [];
    const files: AndroidSharedFileDto[] = filesRaw
      .filter((item): item is Record<string, unknown> => Boolean(item && typeof item === 'object'))
      .map((item) => ({
        path: typeof item.path === 'string' ? item.path : undefined,
        name: typeof item.name === 'string' ? item.name : undefined,
        mime: typeof item.mime === 'string' ? item.mime : undefined,
        size: typeof item.size === 'number' ? item.size : -1,
        error: typeof item.error === 'string' ? item.error : undefined,
      }));
    return {
      subject: typeof parsed.subject === 'string' ? parsed.subject : undefined,
      text: typeof parsed.text === 'string' ? parsed.text : undefined,
      dir: typeof parsed.dir === 'string' ? parsed.dir : undefined,
      sourceApp: typeof parsed.sourceApp === 'string' ? parsed.sourceApp : undefined,
      files: files.length > 0 ? files : undefined,
    };
  } catch {
    return null;
  }
}

export async function publishAndroidWidgetSnapshot(
  json: string,
): Promise<AndroidPublishWidgetSnapshotResult> {
  if (!isTauriRuntime()) {
    return { updated: false, tasksWidgets: 0, calendarWidgets: 0, notesWidgets: 0 };
  }
  return invoke<AndroidPublishWidgetSnapshotResult>(
    `plugin:${ANDROID_PLUGIN_NAME}|publish_widget_snapshot`,
    { json },
  );
}

/**
 * Reads the widget entries queued for the notebook `vault` (its path, the widget snapshot's
 * `vault.id`) without removing them: {@link ackAndroidWidgetInbox} does that once they are saved.
 */
export async function takeAndroidWidgetInbox(vault: string): Promise<AndroidWidgetInboxPayload> {
  if (!isTauriRuntime()) {
    return { actionsJson: '[]', doneItems: [], pendingCount: 0 };
  }
  return invoke<AndroidWidgetInboxPayload>(
    `plugin:${ANDROID_PLUGIN_NAME}|take_widget_inbox`,
    { vault },
  );
}

/** Removes the widget entries `ids` (saved, or discarded by the user) from the device's queue. */
export async function ackAndroidWidgetInbox(ids: string[]): Promise<number> {
  if (!isTauriRuntime() || ids.length === 0) return 0;
  const res = await invoke<{ removed: number }>(
    `plugin:${ANDROID_PLUGIN_NAME}|ack_widget_inbox`,
    { ids },
  );
  return res.removed;
}

/** The placed widgets, and how many entries wait for the notebook `vault`. */
export async function getAndroidWidgetStatus(vault: string): Promise<AndroidWidgetStatus> {
  if (!isTauriRuntime()) {
    return { tasksCount: 0, calendarCount: 0, notesCount: 0, pendingInbox: 0 };
  }
  try {
    return await invoke<AndroidWidgetStatus>(`plugin:${ANDROID_PLUGIN_NAME}|widget_status`, {
      vault,
    });
  } catch {
    return { tasksCount: 0, calendarCount: 0, notesCount: 0, pendingInbox: 0 };
  }
}

export async function takeAndroidSharePayload(): Promise<AndroidSharePayload | null> {
  if (!isTauriRuntime()) return null;
  try {
    const res = await invoke<{ json?: string }>(`plugin:${ANDROID_PLUGIN_NAME}|take_share_payload`);
    return parseAndroidSharePayload(res?.json);
  } catch {
    return null;
  }
}

export async function takeAndroidAutomationUri(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  try {
    const res = await invoke<{ uri?: string }>(`plugin:${ANDROID_PLUGIN_NAME}|take_automation_uri`);
    const uri = typeof res?.uri === 'string' ? res.uri.trim() : '';
    return uri.length > 0 ? uri : null;
  } catch {
    return null;
  }
}

export async function refreshAndroidShortcuts(
  args: AndroidRefreshShortcutsArgs,
): Promise<{ count: number }> {
  if (!isTauriRuntime()) return { count: 0 };
  try {
    return await invoke<{ count: number }>(`plugin:${ANDROID_PLUGIN_NAME}|refresh_shortcuts`, {
      ...args,
    });
  } catch {
    return { count: 0 };
  }
}

export async function setAndroidSecureWindow(
  secure: boolean,
  hideRecents: boolean,
): Promise<void> {
  if (!isTauriRuntime()) return;
  try {
    await invoke<void>(`plugin:${ANDROID_PLUGIN_NAME}|set_secure_window`, {
      secure,
      hideRecents,
    });
  } catch {
    // Non-Android runtimes ignore safely.
  }
}

export async function isAndroidDeviceSecure(): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  try {
    const res = await invoke<{ granted?: boolean }>(`plugin:${ANDROID_PLUGIN_NAME}|is_device_secure`);
    return Boolean(res?.granted);
  } catch {
    return false;
  }
}

export async function authenticateAndroidBiometric(args: {
  title: string;
  subtitle?: string;
  cancelLabel?: string;
}): Promise<AndroidBiometricAuthResult> {
  if (!isTauriRuntime()) {
    return { ok: false, code: 'unavailable', error: 'Biometrics unavailable' };
  }
  try {
    return await invoke<AndroidBiometricAuthResult>(
      `plugin:${ANDROID_PLUGIN_NAME}|authenticate_biometric`,
      args,
    );
  } catch (err) {
    return {
      ok: false,
      code: 'failed',
      error: err instanceof Error ? err.message : String(err),
    };
  }
}

/**
 * Copies a secret — a recovery key, a token, a link that carries one — with the platform's word
 * that it is one, so that it is not kept where copies are kept. Android shows no preview of its
 * text (the plugin's `copy_sensitive_clipboard`); the desktop app marks it for clipboard managers
 * (`clipboard_copy_secret`, `src-tauri/src/secret_clipboard.rs`: KDE's hint on Linux, the
 * concealed type on macOS, out of the history and the cloud clipboard on Windows).
 *
 * In a browser, and wherever the app cannot do it, it is an ordinary copy: better than none.
 * Rejects only when nothing could be copied at all.
 */
export async function copySecretText(text: string, platform: PlatformKind): Promise<void> {
  if (isTauriRuntime() && platform !== 'web' && platform !== 'ios') {
    try {
      if (platform === 'android') {
        await invoke<void>(`plugin:${ANDROID_PLUGIN_NAME}|copy_sensitive_clipboard`, { text });
      } else {
        await invoke<void>('clipboard_copy_secret', { text });
      }
      return;
    } catch {
      // The ordinary copy below.
    }
  }
  if (typeof navigator === 'undefined' || !navigator.clipboard?.writeText) {
    throw new Error('Clipboard API unavailable');
  }
  await navigator.clipboard.writeText(text);
}

export async function scheduleAndroidBackgroundCheck(
  enabled: boolean,
  intervalMinutes?: number,
): Promise<AndroidBackgroundCheckStatus> {
  if (!isTauriRuntime()) {
    return { scheduled: enabled };
  }
  return invoke<AndroidBackgroundCheckStatus>(
    `plugin:${ANDROID_PLUGIN_NAME}|schedule_background_check`,
    {
      enabled,
      ...(intervalMinutes !== undefined ? { intervalMinutes } : {}),
    },
  );
}

export async function runAndroidBackgroundCheckNow(): Promise<AndroidBackgroundCheckRunResult> {
  if (!isTauriRuntime()) {
    return { ok: true, ranAt: new Date().toISOString(), summary: 'ok' };
  }
  return invoke<AndroidBackgroundCheckRunResult>(
    `plugin:${ANDROID_PLUGIN_NAME}|run_background_check_now`,
  );
}

export async function setAndroidAgentService(args: {
  active: boolean;
  title?: string;
  body?: string;
  /** The label of the notification's Stop button; the plugin has its own when it is left out. */
  stop?: string;
  kind?: string;
  count?: number;
}): Promise<{ running: boolean }> {
  if (!isTauriRuntime()) {
    return { running: args.active };
  }
  return invoke<{ running: boolean }>(`plugin:${ANDROID_PLUGIN_NAME}|set_agent_service`, args);
}

export async function pickAndroidSafTree(): Promise<AndroidSafTreeResult> {
  if (!isTauriRuntime()) {
    return { cancelled: true };
  }
  return invoke<AndroidSafTreeResult>(`plugin:${ANDROID_PLUGIN_NAME}|pick_saf_tree`);
}

export async function listAndroidSafTree(treeUri: string): Promise<string> {
  if (!isTauriRuntime()) return '{"documents":[]}';
  const res = await invoke<{ json: string }>(`plugin:${ANDROID_PLUGIN_NAME}|saf_list_tree`, {
    treeUri,
  });
  return res.json;
}

export async function syncAndroidSafFolder(args: {
  treeUri: string;
  localDir: string;
  direction?: 'both' | 'pull' | 'push';
}): Promise<AndroidSafSyncFolderResult> {
  if (!isTauriRuntime()) {
    return {
      copiedToLocal: 0,
      copiedToTree: 0,
      deleted: 0,
      syncedAt: new Date().toISOString(),
    };
  }
  return invoke<AndroidSafSyncFolderResult>(`plugin:${ANDROID_PLUGIN_NAME}|saf_sync_folder`, args);
}

export async function pickAndroidRingtone(
  kind: 'reminder' | 'alarm',
  currentUri?: string,
  options?: { reset?: boolean },
): Promise<AndroidPickRingtoneResult> {
  const reset = Boolean(options?.reset);
  if (!isTauriRuntime()) {
    return { mode: 'default', uri: '', title: '', cancelled: !reset };
  }
  return invoke<AndroidPickRingtoneResult>(`plugin:${ANDROID_PLUGIN_NAME}|pick_ringtone`, {
    kind,
    ...(currentUri ? { currentUri } : {}),
    reset,
  });
}

export async function openAndroidFileWith(
  path: string,
  mime?: string,
): Promise<AndroidOpenWithResult> {
  if (!isTauriRuntime()) return { status: 'failed' };
  return invoke<AndroidOpenWithResult>(`plugin:${ANDROID_PLUGIN_NAME}|open_with_file`, {
    path,
    ...(mime ? { mime } : {}),
  });
}

export async function printAndroidPdf(
  path: string,
  jobName?: string,
): Promise<{ started: boolean }> {
  if (!isTauriRuntime()) return { started: false };
  return invoke<{ started: boolean }>(`plugin:${ANDROID_PLUGIN_NAME}|print_pdf`, {
    path,
    ...(jobName ? { jobName } : {}),
  });
}

export async function captureAndroidCameraPhoto(
  destDir: string,
): Promise<AndroidCaptureCameraResult> {
  if (!isTauriRuntime()) return { cancelled: true };
  return invoke<AndroidCaptureCameraResult>(`plugin:${ANDROID_PLUGIN_NAME}|capture_camera_photo`, {
    destDir,
  });
}

export async function encodeAndroidWavToM4a(
  wavPath: string,
  m4aPath: string,
): Promise<AndroidEncodeAudioResult> {
  if (!isTauriRuntime()) return { ok: false, error: 'Android encoder unavailable' };
  return invoke<AndroidEncodeAudioResult>(`plugin:${ANDROID_PLUGIN_NAME}|encode_wav_to_m4a`, {
    wavPath,
    m4aPath,
  });
}

export async function runAndroidNativeSpellCheck(
  language: string,
  text: string,
): Promise<string> {
  if (!isTauriRuntime()) return '[]';
  const res = await invoke<{ suggestionsJson: string }>(
    `plugin:${ANDROID_PLUGIN_NAME}|native_spell_check`,
    { language, text },
  );
  return res.suggestionsJson;
}

export async function isAndroidPlayBuild(): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  try {
    const res = await invoke<{ granted?: boolean }>(`plugin:${ANDROID_PLUGIN_NAME}|is_play_build`);
    return Boolean(res?.granted);
  } catch {
    return false;
  }
}

export function subscribeAndroidShare(
  onShare: (payload: AndroidSharePayload) => void,
): () => void {
  if (!isTauriRuntime()) return () => {};
  let disposed = false;
  let listener: PluginListener | null = null;
  void addPluginListener<{ json?: string }>(
    ANDROID_PLUGIN_NAME,
    ANDROID_SHARE_RECEIVED_EVENT,
    (event) => {
      if (disposed) return;
      const parsed = parseAndroidSharePayload(event?.json);
      if (parsed) onShare(parsed);
    },
  )
    .then((handle) => {
      if (disposed) {
        safeUnregister(handle);
      } else {
        listener = handle;
      }
    })
    .catch(() => {});
  return () => {
    disposed = true;
    const active = listener;
    listener = null;
    safeUnregister(active);
  };
}

export function subscribeAndroidAutomationUri(onUri: (uri: string) => void): () => void {
  if (!isTauriRuntime()) return () => {};
  let disposed = false;
  let listener: PluginListener | null = null;
  void addPluginListener<{ uri?: string }>(
    ANDROID_PLUGIN_NAME,
    ANDROID_AUTOMATION_URI_EVENT,
    (event) => {
      if (disposed) return;
      const uri = typeof event?.uri === 'string' ? event.uri.trim() : '';
      if (uri) onUri(uri);
    },
  )
    .then((handle) => {
      if (disposed) {
        safeUnregister(handle);
      } else {
        listener = handle;
      }
    })
    .catch(() => {});
  return () => {
    disposed = true;
    const active = listener;
    listener = null;
    safeUnregister(active);
  };
}

export function subscribeAndroidWidgetInbox(onUpdated: () => void): () => void {
  if (!isTauriRuntime()) return () => {};
  let disposed = false;
  let listener: PluginListener | null = null;
  void addPluginListener<Record<string, unknown>>(
    ANDROID_PLUGIN_NAME,
    ANDROID_WIDGET_INBOX_EVENT,
    () => {
      if (!disposed) onUpdated();
    },
  )
    .then((handle) => {
      if (disposed) {
        safeUnregister(handle);
      } else {
        listener = handle;
      }
    })
    .catch(() => {});
  return () => {
    disposed = true;
    const active = listener;
    listener = null;
    safeUnregister(active);
  };
}

/** Calls `onStop` when Stop is tapped in the notification of Android's `AgentService`. */
export function subscribeAndroidAgentStop(onStop: () => void): () => void {
  if (!isTauriRuntime()) return () => {};
  let disposed = false;
  let listener: PluginListener | null = null;
  void addPluginListener<Record<string, unknown>>(
    ANDROID_PLUGIN_NAME,
    ANDROID_AGENT_STOP_EVENT,
    () => {
      if (!disposed) onStop();
    },
  )
    .then((handle) => {
      if (disposed) {
        safeUnregister(handle);
      } else {
        listener = handle;
      }
    })
    .catch(() => {});
  return () => {
    disposed = true;
    const active = listener;
    listener = null;
    safeUnregister(active);
  };
}

// ---------------------------------------------------------------------------
// Milestone 9A: Local LLM, AI SSE Streaming/Tools/Report, ACP Host Sharing,
// Neural E5 Semantic Models & Whisper Speech / Live Dictation
// ---------------------------------------------------------------------------

export type LocalModelKind = 'llm' | 'semantic' | 'speech';

export interface LocalModelProgressDto {
  kind: LocalModelKind;
  modelId: string;
  status: 'idle' | 'downloading' | 'verifying' | 'paused' | 'ready' | 'error' | string;
  receivedBytes: number;
  totalBytes: number;
  percent: number;
  fileName?: string;
  error?: string;
}

export interface LocalLlmModelDto {
  id: string;
  name: string;
  label: string;
  maker: string;
  format: string;
  own: boolean;
  sees: boolean;
  thinks: boolean;
  adapted: boolean;
  bytes: number;
  receivedBytes: number;
  installed: boolean;
  active: boolean;
  status: string;
  percent: number;
  license: string;
  licenseUrl?: string;
  filePath?: string;
  projectorPath?: string;
  architecture?: string;
  quantization?: string;
  sizeLabel?: string;
  trainedContext: number;
  error?: string;
}

export interface LocalLlmStatusDto {
  runtimeAvailable: boolean;
  runtimePath?: string;
  runningModelId?: string;
  recommendedThreads: number;
  contextTokens: number;
  activeModelId: string;
  projectorOverride: string;
  modelsDir: string;
  models: LocalLlmModelDto[];
}

export const DEFAULT_LOCAL_LLM_STATUS: LocalLlmStatusDto = {
  runtimeAvailable: false,
  recommendedThreads: 4,
  contextTokens: 8192,
  activeModelId: '',
  projectorOverride: '',
  modelsDir: '',
  models: [],
};

export interface AiStreamSendArgs {
  streamId?: string;
  threadId?: string;
  messages: AiChatMessageInput[];
  activePageId?: string;
  mode?: string;
  model?: string;
  enableTools?: boolean;
}

export interface AiStreamEventDto {
  streamId: string;
  kind:
    | 'delta'
    | 'thinking'
    | 'tool_call'
    | 'tool_result'
    | 'proposal'
    | 'question'
    | 'drawing'
    | 'done'
    | 'error'
    | string;
  text?: string;
  thinking?: string;
  toolName?: string;
  toolSummary?: string;
  proposal?: AgentProposedChange;
  question?: AgentQuestionCard;
  drawing?: AgentDrawingPreview;
  error?: string;
}

export interface AiStreamFinalResultDto {
  ok: boolean;
  streamId: string;
  text: string;
  thinking: string;
  model: string;
  inputTokens: number;
  outputTokens: number;
  workLog: string;
  proposedChanges: AgentProposedChange[];
  question?: AgentQuestionCard;
  drawings: AgentDrawingPreview[];
  error?: string;
}

export interface ApplyProposedChangeArgs {
  pageId: string;
  title?: string;
  action?: 'edit' | 'create' | string;
  content: string;
  /** The note's text the proposal was made from: an edit is written only over this. */
  baseContent?: string;
}

export interface ApplyProposedChangeResultDto {
  ok: boolean;
  pageId: string;
  title: string;
  /** The note changed after the proposal was made: nothing was written. */
  conflict?: boolean;
  /** With `conflict`: the note as it is now. */
  currentContent?: string;
}

export interface AiBuildReportArgs {
  reason: string;
  comment?: string;
  response: string;
  question?: string;
  placeCode?: string;
  modelOverride?: string;
  emailAddress?: string;
}

export interface AiReportReasonDto {
  id: string;
  label: string;
}

export interface AiBuildReportResultDto {
  title: string;
  body: string;
  githubUrl: string;
  mailtoUrl: string;
  cut: boolean;
  modelLabel: string;
  whereLabel: string;
  reasons: AiReportReasonDto[];
}

export interface AcpShareClientDto {
  id: string;
  name: string;
  lastUsed: string;
  scopes: string[];
}

export interface AcpShareStatusDto {
  running: boolean;
  state: 'stopped' | 'running' | 'error' | string;
  port: number;
  lanUrl: string;
  tailscaleUrl?: string;
  tailscaleAvailable: boolean;
  useTailscale: boolean;
  trustTailnet: boolean;
  cliAvailable: boolean;
  pairingCode?: string;
  pairingUri?: string;
  pairingExpiresAtMs?: number;
  pairingQrSvg?: string;
  pairedClients: AcpShareClientDto[];
  error?: string;
}

export const DEFAULT_ACP_SHARE_STATUS: AcpShareStatusDto = {
  running: false,
  state: 'stopped',
  port: 8790,
  lanUrl: 'http://127.0.0.1:8790',
  tailscaleAvailable: false,
  useTailscale: false,
  trustTailnet: true,
  cliAvailable: false,
  pairedClients: [],
};

export interface SemanticModelInfoDto {
  id: string;
  name: string;
  label: string;
  fileName: string;
  bytes: number;
  receivedBytes: number;
  installed: boolean;
  status: string;
  percent: number;
  license: string;
  error?: string;
}

export interface SemanticModelsStatusDto {
  runtimeAvailable: boolean;
  runtimePath?: string;
  modelsDir: string;
  models: SemanticModelInfoDto[];
}

export interface SpeechModelInfoDto {
  id: string;
  name: string;
  label: string;
  fileName: string;
  bytes: number;
  receivedBytes: number;
  installed: boolean;
  status: string;
  percent: number;
  license: string;
  error?: string;
}

export interface SpeechModelsStatusDto {
  runtimeAvailable: boolean;
  runtimePath?: string;
  recommendedThreads: number;
  languages: string[];
  modelsDir: string;
  models: SpeechModelInfoDto[];
}

export interface SpeechProgressEventDto {
  path: string;
  percent: number;
  stage: string;
  error?: string;
}

export interface SpeechSegmentDto {
  startMs: number;
  endMs: number;
  text: string;
}

export interface SpeechTranscribeResultDto {
  ok: boolean;
  path: string;
  language: string;
  modelId: string;
  text: string;
  segments: SpeechSegmentDto[];
  savedPageId?: string;
  error?: string;
}

export interface DictationSessionStartDto {
  sessionId: string;
  language: string;
  modelId: string;
  runtimeAvailable: boolean;
  modelInstalled: boolean;
  sampleRate: number;
}

export interface DictationUpdateDto {
  sessionId: string;
  active: boolean;
  language: string;
  committed: string;
  provisional: string;
  text: string;
  level: number;
  recordedMs: number;
  error?: string;
}

function normalizeLocalLlmStatus(
  raw: Partial<LocalLlmStatusDto> | null | undefined,
): LocalLlmStatusDto {
  if (!raw) {
    return { ...DEFAULT_LOCAL_LLM_STATUS, models: [] };
  }
  return {
    ...DEFAULT_LOCAL_LLM_STATUS,
    ...raw,
    models: Array.isArray(raw.models) ? raw.models : [],
  };
}

function normalizeAcpShareStatus(
  raw: Partial<AcpShareStatusDto> | null | undefined,
): AcpShareStatusDto {
  if (!raw) {
    return { ...DEFAULT_ACP_SHARE_STATUS, pairedClients: [] };
  }
  return {
    ...DEFAULT_ACP_SHARE_STATUS,
    ...raw,
    pairedClients: Array.isArray(raw.pairedClients) ? raw.pairedClients : [],
  };
}

export async function aiLocalModelsStatus(
  runtimePath?: string | null,
): Promise<LocalLlmStatusDto> {
  if (!isTauriRuntime()) {
    return { ...DEFAULT_LOCAL_LLM_STATUS };
  }
  try {
    const trimmed = runtimePath?.trim();
    const res = await invoke<Partial<LocalLlmStatusDto>>(
      'ai_local_models_status',
      trimmed ? { runtimePath: trimmed } : undefined,
    );
    return normalizeLocalLlmStatus(res);
  } catch {
    return { ...DEFAULT_LOCAL_LLM_STATUS };
  }
}

export async function aiLocalModelDownload(modelId: string): Promise<LocalModelProgressDto> {
  if (!isTauriRuntime()) {
    return {
      kind: 'llm',
      modelId,
      status: 'error',
      receivedBytes: 0,
      totalBytes: 0,
      percent: 0,
      error: 'Local models require the desktop or Android app.',
    };
  }
  return invoke<LocalModelProgressDto>('ai_local_model_download', { modelId });
}

export async function aiLocalModelPause(modelId: string): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke<boolean>('ai_local_model_pause', { modelId });
}

export async function aiLocalModelDelete(modelId: string): Promise<LocalLlmStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_LOCAL_LLM_STATUS };
  return invoke<LocalLlmStatusDto>('ai_local_model_delete', { modelId });
}

export async function aiLocalModelAddCustom(
  path: string,
  name?: string,
  projectorPath?: string,
): Promise<LocalLlmStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_LOCAL_LLM_STATUS };
  return invoke<LocalLlmStatusDto>('ai_local_model_add_custom', {
    path,
    ...(name ? { name } : {}),
    ...(projectorPath ? { projectorPath } : {}),
  });
}

export async function aiLocalModelSetProjector(
  modelId: string,
  projectorPath?: string | null,
): Promise<LocalLlmStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_LOCAL_LLM_STATUS };
  return invoke<LocalLlmStatusDto>('ai_local_model_set_projector', {
    modelId,
    projectorPath: projectorPath ?? null,
  });
}

export async function aiLocalStopServer(): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke<boolean>('ai_local_stop_server');
}

export async function aiSendMessageStream(
  args: AiStreamSendArgs,
): Promise<AiStreamFinalResultDto> {
  const fallbackStreamId = args.streamId || 'stream-fallback';
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      const browserRes = await (await loadBrowserParity()).browserSendAiMessage({
        messages: args.messages,
        activePageId: args.activePageId,
        ...(args.model ? { model: args.model } : {}),
      });
      return {
        ok: browserRes.ok,
        streamId: fallbackStreamId,
        text: browserRes.text,
        thinking: '',
        model: browserRes.model,
        inputTokens: browserRes.inputTokens,
        outputTokens: browserRes.outputTokens,
        workLog: browserRes.model || '',
        proposedChanges: [],
        drawings: [],
        error: browserRes.error,
      };
    }
    return {
      ok: false,
      streamId: fallbackStreamId,
      text: '',
      thinking: '',
      model: '',
      inputTokens: 0,
      outputTokens: 0,
      workLog: '',
      proposedChanges: [],
      drawings: [],
      error: 'Streaming native AI requires the desktop or Android app.',
    };
  }
  try {
    const res = await invoke<Partial<AiStreamFinalResultDto> | null | undefined>(
      'ai_send_message_stream',
      {
        args: {
          streamId: args.streamId ?? '',
          threadId: args.threadId ?? null,
          messages: args.messages,
          activePageId: args.activePageId ?? null,
          mode: args.mode ?? null,
          modelOverride: args.model ?? null,
          enableTools: args.enableTools ?? true,
        },
      },
    );
    if (res && typeof res.ok === 'boolean') {
      return {
        ok: res.ok,
        streamId: res.streamId || fallbackStreamId,
        text: typeof res.text === 'string' ? res.text : '',
        thinking: typeof res.thinking === 'string' ? res.thinking : '',
        model: typeof res.model === 'string' ? res.model : '',
        inputTokens: typeof res.inputTokens === 'number' ? res.inputTokens : 0,
        outputTokens: typeof res.outputTokens === 'number' ? res.outputTokens : 0,
        workLog: typeof res.workLog === 'string' ? res.workLog : '',
        proposedChanges: Array.isArray(res.proposedChanges) ? res.proposedChanges : [],
        ...(res.question ? { question: res.question } : {}),
        drawings: Array.isArray(res.drawings) ? res.drawings : [],
        ...(typeof res.error === 'string' ? { error: res.error } : {}),
      };
    }
  } catch (err) {
    const message = extractAiErrorMessage(err);
    const isCommandUnavailable =
      /command .* not found|unknown command|unhandled command|not implemented|not available/i.test(
        message,
      );
    if (!isCommandUnavailable) {
      console.error('[brulion] ai_send_message_stream failed:', err);
      return {
        ok: false,
        streamId: fallbackStreamId,
        text: '',
        thinking: '',
        model: '',
        inputTokens: 0,
        outputTokens: 0,
        workLog: '',
        proposedChanges: [],
        drawings: [],
        error: message,
      };
    }
    // Fall back to non-streaming ai_send_message if streaming command is not mocked/available
  }
  const plain = await sendNativeAiMessage({
    messages: args.messages,
    ...(args.activePageId ? { activePageId: args.activePageId } : {}),
    ...(args.mode ? { mode: args.mode } : {}),
    ...(args.model ? { model: args.model } : {}),
  });
  return {
    ok: plain.ok,
    streamId: fallbackStreamId,
    text: plain.text,
    thinking: '',
    model: plain.model,
    inputTokens: plain.inputTokens,
    outputTokens: plain.outputTokens,
    workLog: '',
    proposedChanges: [],
    drawings: [],
    ...(plain.error ? { error: plain.error } : {}),
  };
}

export async function aiCancelStream(streamId: string): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke<boolean>('ai_cancel_stream', { streamId });
}

export async function aiApplyProposedChange(
  args: ApplyProposedChangeArgs,
): Promise<ApplyProposedChangeResultDto> {
  if (!isTauriRuntime()) {
    return { ok: false, pageId: args.pageId, title: args.title ?? '' };
  }
  return invoke<ApplyProposedChangeResultDto>('ai_apply_proposed_change', {
    args: {
      pageId: args.pageId,
      title: args.title ?? '',
      action: args.action ?? 'edit',
      content: args.content,
      ...(args.baseContent !== undefined ? { baseContent: args.baseContent } : {}),
    },
  });
}

const REPORT_REASON_LABELS: Record<string, string> = {
  offensive: 'Offensive or hateful',
  sexual: 'Sexual content',
  violent: 'Violent or dangerous',
  harassment: 'Harassment',
  false: 'False or misleading',
  other: 'Other',
};

export async function aiBuildReport(args: AiBuildReportArgs): Promise<AiBuildReportResultDto> {
  if (isTauriRuntime()) {
    try {
      return await invoke<AiBuildReportResultDto>('ai_build_report', {
        args: {
          reason: args.reason,
          comment: args.comment ?? '',
          response: args.response,
          question: args.question ?? '',
          placeCode: args.placeCode ?? 'chat',
          modelOverride: args.modelOverride ?? '',
          emailAddress: args.emailAddress ?? '',
        },
      });
    } catch {
      // fall through to deterministic offline preview
    }
  }
  const reasonLabel = REPORT_REASON_LABELS[args.reason] ?? args.reason ?? 'Other';
  const modelLabel = args.modelOverride?.trim() || 'Brulion AI';
  const lines = [
    `Reason: ${reasonLabel}`,
    ...(args.comment?.trim() ? ['', 'Comment:', args.comment.trim()] : []),
    ...(args.question?.trim() ? ['', 'Prompt:', args.question.trim()] : []),
    '',
    'Response:',
    args.response.trim(),
    '',
    `Model: ${modelLabel}`,
  ];
  const fullBody = lines.join('\n');
  const maxUrlBody = 1800;
  const cut = fullBody.length > maxUrlBody;
  const linkBody = cut ? `${fullBody.slice(0, maxUrlBody)}\n…` : fullBody;
  const title = `AI response report: ${reasonLabel}`;
  const githubUrl = `https://github.com/janusz-bit/brulion/issues/new?title=${encodeURIComponent(title)}&body=${encodeURIComponent(linkBody)}`;
  const mailtoUrl = `mailto:${encodeURIComponent(args.emailAddress || 'report@brulion.app')}?subject=${encodeURIComponent(title)}&body=${encodeURIComponent(linkBody)}`;
  return {
    title,
    body: fullBody,
    githubUrl,
    mailtoUrl,
    cut,
    modelLabel,
    whereLabel: args.placeCode || 'chat',
    reasons: Object.entries(REPORT_REASON_LABELS).map(([id, label]) => ({ id, label })),
  };
}

export async function acpShareStatus(options?: {
  probeTailscale?: boolean;
}): Promise<AcpShareStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_ACP_SHARE_STATUS };
  try {
    const res =
      typeof options?.probeTailscale === 'boolean'
        ? await invoke<Partial<AcpShareStatusDto>>('acp_share_status', {
            probeTailscale: options.probeTailscale,
          })
        : await invoke<Partial<AcpShareStatusDto>>('acp_share_status');
    return normalizeAcpShareStatus(res);
  } catch {
    return { ...DEFAULT_ACP_SHARE_STATUS };
  }
}

export async function acpShareConfigure(options: {
  port?: number;
  useTailscale?: boolean;
  trustTailnet?: boolean;
}): Promise<AcpShareStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_ACP_SHARE_STATUS };
  const res = await invoke<Partial<AcpShareStatusDto>>('acp_share_configure', {
    ...(typeof options.port === 'number' ? { port: options.port } : {}),
    ...(typeof options.useTailscale === 'boolean' ? { useTailscale: options.useTailscale } : {}),
    ...(typeof options.trustTailnet === 'boolean' ? { trustTailnet: options.trustTailnet } : {}),
  });
  return normalizeAcpShareStatus(res);
}

export async function acpShareStart(options?: {
  port?: number;
  useTailscale?: boolean;
  trustTailnet?: boolean;
}): Promise<AcpShareStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_ACP_SHARE_STATUS };
  const res = await invoke<Partial<AcpShareStatusDto>>('acp_share_start', {
    ...(typeof options?.port === 'number' ? { port: options.port } : {}),
    ...(typeof options?.useTailscale === 'boolean' ? { useTailscale: options.useTailscale } : {}),
    ...(typeof options?.trustTailnet === 'boolean' ? { trustTailnet: options.trustTailnet } : {}),
  });
  return normalizeAcpShareStatus(res);
}

export async function acpShareStop(): Promise<AcpShareStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_ACP_SHARE_STATUS };
  const res = await invoke<Partial<AcpShareStatusDto>>('acp_share_stop');
  return normalizeAcpShareStatus(res);
}

export async function acpShareCreatePairingCode(): Promise<AcpShareStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_ACP_SHARE_STATUS };
  const res = await invoke<Partial<AcpShareStatusDto>>('acp_share_create_pairing_code');
  return normalizeAcpShareStatus(res);
}

export async function acpShareRevokeDevice(deviceId: string): Promise<AcpShareStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_ACP_SHARE_STATUS };
  const res = await invoke<Partial<AcpShareStatusDto>>('acp_share_revoke_device', { deviceId });
  return normalizeAcpShareStatus(res);
}

export async function acpShareUpdateScopes(
  deviceId: string,
  scopes: string[],
): Promise<AcpShareStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_ACP_SHARE_STATUS };
  const res = await invoke<Partial<AcpShareStatusDto>>('acp_share_update_scopes', {
    deviceId,
    scopes,
  });
  return normalizeAcpShareStatus(res);
}

// ---------------------------------------------------------------------------
// Cross-Device Remote Threads & Projects (`remote_threads.rs`)
// ---------------------------------------------------------------------------

export interface RemoteThreadSummaryDto {
  path: string;
  name: string;
  partner: string;
  partnerName: string;
  state: 'running' | 'queued' | 'asking' | 'failed' | 'idle' | string;
  status: string;
  question: string;
  failure: string;
  project: string;
  worktree: string;
  branch: string;
  messages: number;
  waiting: number;
  held: boolean;
  ended: string;
  changed: number;
}

export interface RemoteThreadQuestionDto {
  text: string;
  details: string;
  options: string[];
  plan: string;
  file: string;
  oldText: string;
  newText: string;
}

export interface RemoteThreadToolDto {
  title: string;
  status: string;
  kind: string;
}

export interface RemoteThreadStepDto {
  content: string;
  status: string;
}

export interface RemoteThreadOptionChoiceDto {
  value: string;
  name: string;
  group: string;
}

export interface RemoteThreadOptionDto {
  id: string;
  name: string;
  description: string;
  boolean: boolean;
  current: string;
  currentName: string;
  choices: RemoteThreadOptionChoiceDto[];
}

export interface RemoteThreadDetailDto {
  path: string;
  state: string;
  status: string;
  partial: string;
  partialCut: boolean;
  thoughts: string;
  failure: string;
  tools: RemoteThreadToolDto[];
  plan: RemoteThreadStepDto[];
  question?: RemoteThreadQuestionDto;
  waiting: string[];
  held: boolean;
  options: RemoteThreadOptionDto[];
  messages: number;
}

export interface RemoteChatPartnerDto {
  id: string;
  name: string;
  running: number;
}

export interface RemoteProjectDto {
  id: string;
  name: string;
  path: string;
}

export interface RemoteHostStateDto {
  deviceId: string;
  name: string;
  host: string;
  url: string;
  online: boolean;
  appAvailable: boolean;
  features: string[];
  revision: number;
  chats: RemoteThreadSummaryDto[];
  detail?: RemoteThreadDetailDto;
  agents: RemoteChatPartnerDto[];
  projects: RemoteProjectDto[];
  error?: string;
  /**
   * Set for a device that publishes its threads through a host (a phone, the browser), not for a
   * host itself: that host's id among the paired ones — `self` for this app's own `acp serve` —
   * and its name. Such a device's `deviceId` is `<host>~<device>`.
   */
  viaDeviceId?: string;
  viaName?: string;
  /** What a published device is. */
  kind?: 'phone' | 'browser' | 'computer' | string;
  /** A published device's connection as its host knows it. */
  connection?: 'online' | 'asleep' | 'offline' | string;
  /** When the host last heard of a published device (ISO 8601, UTC). */
  lastSeen?: string;
  /** What this device may do on a published device's threads. */
  canSteer?: boolean;
  canStart?: boolean;
  /** True when hydrated from the device-local offline cache. */
  cached?: boolean;
  /** When this device's remote overview was last synced live (ISO 8601, UTC). */
  lastSyncedAt?: string;
}

export interface RemoteOverviewDto {
  devices: RemoteHostStateDto[];
}

/** A picture sent with a message of a remote thread, as its host's notebook names it. */
export interface RemoteThreadPictureDto {
  /** Its file in the host's notebook (`assets/chat-<token>-photo.jpg`). */
  path: string;
  /** Its own name (`photo.jpg`). */
  name: string;
}

export interface RemoteThreadMessageDto {
  id: string;
  role: 'user' | 'assistant' | string;
  /** The message without its pictures' lines. */
  text: string;
  timestamp: string;
  pictures?: RemoteThreadPictureDto[];
}

/** A picture the composer sends with a message: its file's name and bytes in base64. */
export interface RemotePictureInput {
  name: string;
  data: string;
}

/** The bytes of a remote thread's picture (`acp_remote_thread_picture`). */
export interface RemotePictureDto {
  path: string;
  mimeType: string;
  /** Base64. */
  data: string;
}

export interface RemoteThreadSnapshotDto {
  deviceId: string;
  path: string;
  revision: number;
  chat?: RemoteThreadSummaryDto;
  detail?: RemoteThreadDetailDto;
  messages: RemoteThreadMessageDto[];
  pageLoaded: boolean;
  error?: string;
  /** True when returned from the device-local offline cache. */
  cached?: boolean;
  /** When this transcript was last synced live (ISO 8601, UTC). */
  lastSyncedAt?: string;
}

export interface RemoteActionResultDto {
  ok: boolean;
  path: string;
  flag?: boolean;
  message?: string;
}

export interface RemoteStartResultDto {
  ok: boolean;
  path: string;
  worktree?: string;
  branch?: string;
  message?: string;
}

export interface RemoteBranchDto {
  name: string;
  remote: boolean;
  current: boolean;
  isDefault: boolean;
}

export interface RemoteBranchesResultDto {
  ok: boolean;
  branches: RemoteBranchDto[];
  error?: string;
}

export interface RemoteFileChangeDto {
  path: string;
  oldPath?: string;
  change: string;
  additions: number;
  deletions: number;
  binary: boolean;
}

export interface RemoteProjectChangesDto {
  ok: boolean;
  changes: RemoteFileChangeDto[];
  truncated: boolean;
  error?: string;
}

export type RemoteTerminalState =
  | 'running'
  | 'reconnecting'
  | 'exited'
  | 'disconnected'
  | 'failed'
  | 'closed';

export interface RemoteTerminalSnapshotDto {
  sessionId: string;
  remoteTerminalId: string;
  deviceId: string;
  project: string;
  worktree?: string;
  title: string;
  cwd: string;
  cols: number;
  rows: number;
  state: RemoteTerminalState;
  running: boolean;
  exitCode?: number | null;
  reconnectAttempt: number;
  error?: string;
  errorCode?: string;
  altScreen: boolean;
  cursorRow: number;
  cursorCol: number;
  cursorVisible: boolean;
  cursorShape: string;
  historySize: number;
  historyRows: PtyRowDto[];
  screenRows: PtyRowDto[];
}

export interface AcpThreadSessionDto {
  linked: boolean;
  sessionId?: string;
  path?: string;
  threadId?: string;
  agentId?: string;
  agentName?: string;
  status?: string;
  notesAccess?: boolean;
  workingDir?: string;
  worktreePath?: string;
  branch?: string;
  acpSessionId?: string;
  streamingText?: string;
  streamingThoughts?: string;
  pendingApprovals: AcpApprovalRequestDto[];
  sessionInfo?: AcpSessionInfoDto;
  activity?: AcpActivityDto;
  queuedPrompts?: string[];
  queueHeld?: boolean;
  error?: string;
}

export interface AcpThreadSendResultDto {
  routed: boolean;
  sessionId?: string;
  path?: string;
  threadId?: string;
  agentId?: string;
  agentName?: string;
  status?: string;
  notesAccess?: boolean;
  workingDir?: string;
  worktreePath?: string;
  branch?: string;
  envMode?: string;
  acpSessionId?: string;
  queued?: boolean;
  queuedPrompts?: string[];
  sessionInfo?: AcpSessionInfoDto;
  needsAcpSetup?: boolean;
  setupReason?: string;
  /**
   * The agent runs on a paired computer, which may not have the message yet: `acpMessageDelivery`
   * tells what became of it.
   */
  deliveryId?: string;
}

/** What became of a message for an agent of a paired computer. */
export interface AcpDeliveryDto {
  /** It was not sent, and is in its thread no more: it belongs into its field again. */
  givenBack: boolean;
  /** Why, in the user's language; not `givenBack`: it was not sent, and its thread keeps it. */
  reason?: string;
  /** Of several messages given back, the one with the smaller number was written first. */
  order: number;
}

export interface AcpThreadSendArgs {
  threadId?: string;
  prompt: string;
  project?: string;
  mode?: string;
  model?: string;
  agentId?: string;
  notesAccess?: boolean;
  envMode?: string;
  baseBranch?: string;
  targetDeviceId?: string;
  deliveryMode?: 'send' | 'queue' | 'steer';
  autoStart?: boolean;
  sessionOptions?: Record<string, string>;
}

export interface AcpThreadNotesAccessDto {
  ok: boolean;
  threadId: string;
  notesAccess: boolean;
  sessionId?: string;
  restarted: boolean;
}

export interface AcpThreadDelegateArgs {
  parentThreadId: string;
  fromMessageId?: string;
  targetAgentId: string;
  prompt: string;
  notesAccess?: boolean;
  envMode?: 'same' | 'worktree';
  baseBranch?: string;
  targetDeviceId?: string;
}

function normalizeAcpThreadSendResult(
  res: Partial<AcpThreadSendResultDto> | null | undefined,
): AcpThreadSendResultDto {
  if (!res || res.routed !== true || typeof res.sessionId !== 'string' || !res.sessionId) {
    return {
      routed: false,
      ...(typeof res?.needsAcpSetup === 'boolean' ? { needsAcpSetup: res.needsAcpSetup } : {}),
      ...(typeof res?.setupReason === 'string' && res.setupReason.length > 0
        ? { setupReason: res.setupReason }
        : {}),
    };
  }
  return {
    routed: true,
    sessionId: res.sessionId,
    ...(typeof res.path === 'string' && res.path.length > 0 ? { path: res.path } : {}),
    ...(typeof res.threadId === 'string' && res.threadId.length > 0
      ? { threadId: res.threadId }
      : {}),
    ...(typeof res.agentId === 'string' && res.agentId.length > 0 ? { agentId: res.agentId } : {}),
    ...(typeof res.agentName === 'string' && res.agentName.length > 0
      ? { agentName: res.agentName }
      : {}),
    ...(typeof res.status === 'string' && res.status.length > 0 ? { status: res.status } : {}),
    ...(typeof res.notesAccess === 'boolean' ? { notesAccess: res.notesAccess } : {}),
    ...(typeof res.workingDir === 'string' && res.workingDir.length > 0
      ? { workingDir: res.workingDir }
      : {}),
    ...(typeof res.worktreePath === 'string' && res.worktreePath.length > 0
      ? { worktreePath: res.worktreePath }
      : {}),
    ...(typeof res.branch === 'string' && res.branch.length > 0 ? { branch: res.branch } : {}),
    ...(typeof res.envMode === 'string' && res.envMode.length > 0 ? { envMode: res.envMode } : {}),
    ...(typeof res.acpSessionId === 'string' && res.acpSessionId.length > 0
      ? { acpSessionId: res.acpSessionId }
      : {}),
    ...(typeof res.queued === 'boolean' ? { queued: res.queued } : {}),
    ...(Array.isArray(res.queuedPrompts)
      ? {
          queuedPrompts: res.queuedPrompts.filter((p): p is string => typeof p === 'string'),
        }
      : {}),
    ...(res.sessionInfo ? { sessionInfo: res.sessionInfo } : {}),
    ...(typeof res.needsAcpSetup === 'boolean' ? { needsAcpSetup: res.needsAcpSetup } : {}),
    ...(typeof res.setupReason === 'string' && res.setupReason.length > 0
      ? { setupReason: res.setupReason }
      : {}),
    ...(typeof res.deliveryId === 'string' && res.deliveryId.length > 0
      ? { deliveryId: res.deliveryId }
      : {}),
  };
}

/**
 * Answers once it is known what became of the message `deliveryId`: the paired computer has it, or
 * it is given back, and this window has it alone. Ask once, and at once: a message nobody asks
 * about stays in its thread.
 */
export async function acpMessageDelivery(deliveryId: string): Promise<AcpDeliveryDto> {
  let isTakenBack = false;
  let delivery: Partial<AcpDeliveryDto> | null | undefined;
  try {
    delivery = await invoke<Partial<AcpDeliveryDto> | null | undefined>('acp_message_delivery', {
      deliveryId,
    });
    // (A page that is gone by now takes nothing, and the thread keeps the message.)
    if (delivery?.givenBack === true) {
      isTakenBack = (await invoke<boolean>('acp_message_take_back', { deliveryId })) === true;
    }
  } catch (err) {
    // (Its thread keeps a message nobody takes back.)
    const reason = err instanceof Error ? err.message : String(err);
    void diagLogEvent('app', 'warning', `a message's delivery is not known: ${reason}`);
  }
  return {
    givenBack: isTakenBack,
    ...(typeof delivery?.reason === 'string' && delivery.reason.length > 0
      ? { reason: delivery.reason }
      : {}),
    order: typeof delivery?.order === 'number' ? delivery.order : 0,
  };
}

export async function acpThreadSession(args: {
  threadId: string;
  project?: string;
  mode?: string;
  model?: string;
  sync?: boolean;
}): Promise<AcpThreadSessionDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.threadSession(args);
  }
  if (!isTauriRuntime() || !args.threadId.trim()) {
    return { linked: false, pendingApprovals: [] };
  }
  try {
    const res = await invoke<Partial<AcpThreadSessionDto> | null | undefined>(
      'acp_thread_session',
      {
        threadId: args.threadId,
        ...(args.project ? { project: args.project } : {}),
        ...(args.mode ? { mode: args.mode } : {}),
        ...(args.model ? { model: args.model } : {}),
        ...(typeof args.sync === 'boolean' ? { sync: args.sync } : {}),
      },
    );
    if (!res || res.linked !== true || typeof res.sessionId !== 'string' || !res.sessionId) {
      return { linked: false, pendingApprovals: [] };
    }
    return {
      linked: true,
      sessionId: res.sessionId,
      ...(typeof res.path === 'string' && res.path.length > 0 ? { path: res.path } : {}),
      ...(typeof res.threadId === 'string' && res.threadId.length > 0
        ? { threadId: res.threadId }
        : { threadId: args.threadId }),
      ...(typeof res.agentId === 'string' && res.agentId.length > 0 ? { agentId: res.agentId } : {}),
      ...(typeof res.agentName === 'string' && res.agentName.length > 0
        ? { agentName: res.agentName }
        : {}),
      ...(typeof res.status === 'string' && res.status.length > 0 ? { status: res.status } : {}),
      ...(typeof res.notesAccess === 'boolean' ? { notesAccess: res.notesAccess } : {}),
      ...(typeof res.workingDir === 'string' && res.workingDir.length > 0
        ? { workingDir: res.workingDir }
        : {}),
      ...(typeof res.worktreePath === 'string' && res.worktreePath.length > 0
        ? { worktreePath: res.worktreePath }
        : {}),
      ...(typeof res.branch === 'string' && res.branch.length > 0 ? { branch: res.branch } : {}),
      ...(typeof res.acpSessionId === 'string' && res.acpSessionId.length > 0
        ? { acpSessionId: res.acpSessionId }
        : {}),
      ...(typeof res.streamingText === 'string' && res.streamingText.length > 0
        ? { streamingText: res.streamingText }
        : {}),
      ...(typeof res.streamingThoughts === 'string' && res.streamingThoughts.length > 0
        ? { streamingThoughts: res.streamingThoughts }
        : {}),
      pendingApprovals: Array.isArray(res.pendingApprovals) ? res.pendingApprovals : [],
      ...(res.sessionInfo ? { sessionInfo: res.sessionInfo } : {}),
      ...(res.activity ? { activity: res.activity } : {}),
      ...(Array.isArray(res.queuedPrompts)
        ? {
            queuedPrompts: res.queuedPrompts.filter((p): p is string => typeof p === 'string'),
          }
        : {}),
      ...(typeof res.queueHeld === 'boolean' ? { queueHeld: res.queueHeld } : {}),
      ...(typeof res.error === 'string' && res.error.length > 0 ? { error: res.error } : {}),
    };
  } catch {
    return { linked: false, pendingApprovals: [] };
  }
}

export async function acpThreadSend(args: AcpThreadSendArgs): Promise<AcpThreadSendResultDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.threadSend(args);
  }
  if (!isTauriRuntime() || !args.prompt.trim()) {
    return { routed: false };
  }
  const payload: Record<string, unknown> = { prompt: args.prompt };
  if (args.threadId) payload.threadId = args.threadId;
  if (args.project) payload.project = args.project;
  if (args.mode) payload.mode = args.mode;
  if (args.model) payload.model = args.model;
  if (args.agentId) payload.agentId = args.agentId;
  if (typeof args.notesAccess === 'boolean') payload.notesAccess = args.notesAccess;
  if (args.envMode) payload.envMode = args.envMode;
  if (args.baseBranch) payload.baseBranch = args.baseBranch;
  if (args.targetDeviceId) payload.targetDeviceId = args.targetDeviceId;
  if (args.deliveryMode) payload.deliveryMode = args.deliveryMode;
  if (typeof args.autoStart === 'boolean') payload.autoStart = args.autoStart;
  if (args.sessionOptions && Object.keys(args.sessionOptions).length > 0) {
    payload.sessionOptions = args.sessionOptions;
  }
  const res = await invoke<Partial<AcpThreadSendResultDto> | null | undefined>(
    'acp_thread_send',
    payload,
  );
  return normalizeAcpThreadSendResult(res);
}

export async function acpThreadSetNotesAccess(
  threadId: string,
  notesAccess: boolean,
): Promise<AcpThreadNotesAccessDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.threadSetNotesAccess(threadId, notesAccess);
  }
  if (!isTauriRuntime() || !threadId.trim()) {
    return { ok: false, threadId, notesAccess, restarted: false };
  }
  const res = await invoke<Partial<AcpThreadNotesAccessDto> | null | undefined>(
    'acp_thread_set_notes_access',
    { threadId, notesAccess },
  );
  return {
    ok: Boolean(res?.ok),
    threadId: typeof res?.threadId === 'string' && res.threadId.length > 0 ? res.threadId : threadId,
    notesAccess: typeof res?.notesAccess === 'boolean' ? res.notesAccess : notesAccess,
    ...(typeof res?.sessionId === 'string' && res.sessionId.length > 0
      ? { sessionId: res.sessionId }
      : {}),
    restarted: Boolean(res?.restarted),
  };
}

export async function acpThreadDelegate(
  args: AcpThreadDelegateArgs,
): Promise<AcpThreadSendResultDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.threadDelegate(args);
  }
  if (!isTauriRuntime() || !args.parentThreadId.trim() || !args.prompt.trim()) {
    return { routed: false };
  }
  const payload: Record<string, unknown> = {
    parentThreadId: args.parentThreadId,
    targetAgentId: args.targetAgentId,
    prompt: args.prompt,
  };
  if (args.fromMessageId) payload.fromMessageId = args.fromMessageId;
  if (typeof args.notesAccess === 'boolean') payload.notesAccess = args.notesAccess;
  if (args.envMode) payload.envMode = args.envMode;
  if (args.baseBranch) payload.baseBranch = args.baseBranch;
  if (args.targetDeviceId) payload.targetDeviceId = args.targetDeviceId;
  const res = await invoke<Partial<AcpThreadSendResultDto> | null | undefined>(
    'acp_thread_delegate',
    payload,
  );
  return normalizeAcpThreadSendResult(res);
}

export const DEFAULT_REMOTE_OVERVIEW: RemoteOverviewDto = { devices: [] };

export async function acpRemoteOverview(options?: {
  watchDeviceId?: string;
  watchPath?: string;
}): Promise<RemoteOverviewDto> {
  if (!isTauriRuntime()) return { devices: [] };
  try {
    const res = await invoke<Partial<RemoteOverviewDto>>('acp_remote_overview', {
      ...(options?.watchDeviceId ? { watchDeviceId: options.watchDeviceId } : {}),
      ...(options?.watchPath ? { watchPath: options.watchPath } : {}),
    });
    return {
      devices: Array.isArray(res?.devices) ? res.devices : [],
    };
  } catch {
    return { devices: [] };
  }
}

/** How publishing this device's own threads to one paired host goes. */
export interface DevicePublishLinkDto {
  /** The paired host's id (`acp_devices_manage`'s). */
  deviceId: string;
  name: string;
  state: 'connecting' | 'publishing' | 'oldHost' | 'unpaired' | 'offline' | string;
  /** How many of this device's threads another device follows there now. */
  watched: number;
  lastPublished?: string;
  error?: string;
}

export interface DevicePublishStatusDto {
  /** Whether this device publishes its threads (a phone; a computer serves instead). */
  enabled: boolean;
  kind: 'phone' | 'computer' | '' | string;
  links: DevicePublishLinkDto[];
}

export const DEFAULT_DEVICE_PUBLISH_STATUS: DevicePublishStatusDto = {
  enabled: false,
  kind: '',
  links: [],
};

/**
 * Whether this device publishes its own threads to the hosts it is paired with
 * (`POST /acp/v1/devices/publish`, `GET /acp/v1/devices/inbox`), and how that goes per host.
 */
export async function acpDevicePublishStatus(): Promise<DevicePublishStatusDto> {
  if (!isTauriRuntime()) return DEFAULT_DEVICE_PUBLISH_STATUS;
  try {
    const res = await invoke<Partial<DevicePublishStatusDto>>('acp_device_publish_status');
    return {
      enabled: res?.enabled === true,
      kind: typeof res?.kind === 'string' ? res.kind : '',
      links: Array.isArray(res?.links) ? res.links : [],
    };
  } catch {
    return DEFAULT_DEVICE_PUBLISH_STATUS;
  }
}

export async function acpRemoteThreadRead(args: {
  deviceId: string;
  path: string;
  since?: number;
  waitSecs?: number;
  includePage?: boolean;
}): Promise<RemoteThreadSnapshotDto> {
  if (!isTauriRuntime()) {
    return {
      deviceId: args.deviceId,
      path: args.path,
      revision: 0,
      messages: [],
      pageLoaded: false,
      error: 'Remote threads require the desktop or Android app.',
    };
  }
  const res = await invoke<Partial<RemoteThreadSnapshotDto>>('acp_remote_thread_read', {
    deviceId: args.deviceId,
    path: args.path,
    ...(typeof args.since === 'number' ? { since: args.since } : {}),
    ...(typeof args.waitSecs === 'number' ? { waitSecs: args.waitSecs } : {}),
    ...(typeof args.includePage === 'boolean' ? { includePage: args.includePage } : {}),
  });
  return {
    deviceId: res?.deviceId ?? args.deviceId,
    path: res?.path ?? args.path,
    revision: typeof res?.revision === 'number' ? res.revision : 0,
    ...(res?.chat ? { chat: res.chat } : {}),
    ...(res?.detail ? { detail: res.detail } : {}),
    messages: Array.isArray(res?.messages) ? res.messages : [],
    pageLoaded: Boolean(res?.pageLoaded),
    ...(typeof res?.error === 'string' ? { error: res.error } : {}),
    ...(typeof res?.cached === 'boolean' ? { cached: res.cached } : {}),
    ...(typeof res?.lastSyncedAt === 'string' ? { lastSyncedAt: res.lastSyncedAt } : {}),
  };
}

/**
 * Sends, queues or steers a message in a remote thread, with the pictures attached to it. Pictures
 * the host refuses (no PNG, JPEG, WebP or GIF, or too large) fail with an error that starts with
 * `bad_pictures:`.
 * `id`: the message's own; sent again under the same one it arrives once. An error is for the user,
 * in their language.
 */
export async function acpRemoteThreadSend(args: {
  deviceId: string;
  path: string;
  text: string;
  id?: string;
  mode?: '' | 'queue' | 'steer';
  pictures?: RemotePictureInput[];
}): Promise<RemoteActionResultDto> {
  if (!isTauriRuntime()) {
    throw new Error('Remote threads require the desktop or Android app.');
  }
  return invoke<RemoteActionResultDto>('acp_remote_thread_send', {
    deviceId: args.deviceId,
    path: args.path,
    text: args.text,
    ...(args.id ? { id: args.id } : {}),
    ...(args.mode ? { mode: args.mode } : {}),
    ...(args.pictures && args.pictures.length > 0 ? { pictures: args.pictures } : {}),
  });
}

/** Reads a picture sent with a message of a remote thread (`GET /acp/v1/chats/picture`). */
export async function acpRemoteThreadPicture(args: {
  deviceId: string;
  picturePath: string;
}): Promise<RemotePictureDto> {
  if (!isTauriRuntime()) {
    throw new Error('Remote threads require the desktop or Android app.');
  }
  return invoke<RemotePictureDto>('acp_remote_thread_picture', {
    deviceId: args.deviceId,
    picturePath: args.picturePath,
  });
}

/** Starts a thread on another computer. `id` and its errors: as `acpRemoteThreadSend`'s. */
export async function acpRemoteThreadStart(args: {
  deviceId: string;
  text: string;
  id?: string;
  project?: string;
  partner?: string;
  worktree?: string;
  branch?: string;
  createWorktree?: boolean;
}): Promise<RemoteStartResultDto> {
  if (!isTauriRuntime()) {
    throw new Error('Remote threads require the desktop or Android app.');
  }
  return invoke<RemoteStartResultDto>('acp_remote_thread_start', {
    deviceId: args.deviceId,
    text: args.text,
    ...(args.id ? { id: args.id } : {}),
    ...(args.project ? { project: args.project } : {}),
    ...(args.partner ? { partner: args.partner } : {}),
    ...(args.worktree ? { worktree: args.worktree } : {}),
    ...(args.branch ? { branch: args.branch } : {}),
    ...(typeof args.createWorktree === 'boolean' ? { createWorktree: args.createWorktree } : {}),
  });
}

export async function acpRemoteThreadStop(
  deviceId: string,
  path: string,
): Promise<RemoteActionResultDto> {
  if (!isTauriRuntime()) {
    return { ok: false, path };
  }
  return invoke<RemoteActionResultDto>('acp_remote_thread_stop', { deviceId, path });
}

export async function acpRemoteThreadAnswer(
  deviceId: string,
  path: string,
  option: string,
): Promise<RemoteActionResultDto> {
  if (!isTauriRuntime()) {
    return { ok: false, path };
  }
  return invoke<RemoteActionResultDto>('acp_remote_thread_answer', { deviceId, path, option });
}

export async function acpRemoteThreadOption(
  deviceId: string,
  path: string,
  option: string,
  value: string,
): Promise<RemoteActionResultDto> {
  if (!isTauriRuntime()) {
    return { ok: false, path };
  }
  return invoke<RemoteActionResultDto>('acp_remote_thread_option', {
    deviceId,
    path,
    option,
    value,
  });
}

export async function acpRemoteThreadResume(
  deviceId: string,
  path: string,
): Promise<RemoteActionResultDto> {
  if (!isTauriRuntime()) {
    return { ok: false, path };
  }
  return invoke<RemoteActionResultDto>('acp_remote_thread_resume', { deviceId, path });
}

export async function acpRemoteThreadDelete(
  deviceId: string,
  path: string,
): Promise<RemoteActionResultDto> {
  if (!isTauriRuntime()) {
    return { ok: false, path };
  }
  return invoke<RemoteActionResultDto>('acp_remote_thread_delete', { deviceId, path });
}

export async function acpRemoteThreadRename(
  deviceId: string,
  path: string,
  title: string,
): Promise<RemoteActionResultDto> {
  if (!isTauriRuntime()) {
    return { ok: false, path };
  }
  return invoke<RemoteActionResultDto>('acp_remote_thread_rename', { deviceId, path, title });
}

export async function acpRemoteProjectBranches(
  deviceId: string,
  project: string,
): Promise<RemoteBranchesResultDto> {
  if (!isTauriRuntime()) {
    return { ok: false, branches: [] };
  }
  return invoke<RemoteBranchesResultDto>('acp_remote_project_branches', { deviceId, project });
}

export async function acpRemoteProjectChanges(
  deviceId: string,
  project: string,
  worktree?: string,
): Promise<RemoteProjectChangesDto> {
  if (!isTauriRuntime()) {
    return { ok: false, changes: [], truncated: false };
  }
  return invoke<RemoteProjectChangesDto>('acp_remote_project_changes', {
    deviceId,
    project,
    ...(worktree ? { worktree } : {}),
  });
}

function emptyRemoteTerminalSnapshot(
  sessionId: string,
  deviceId: string,
  project: string,
  cols = 100,
  rows = 28,
): RemoteTerminalSnapshotDto {
  return {
    sessionId,
    remoteTerminalId: '',
    deviceId,
    project,
    title: project || 'Terminal',
    cwd: '',
    cols,
    rows,
    state: 'failed',
    running: false,
    exitCode: null,
    reconnectAttempt: 0,
    altScreen: false,
    cursorRow: 0,
    cursorCol: 0,
    cursorVisible: false,
    cursorShape: 'block',
    historySize: 0,
    historyRows: [],
    screenRows: [],
  };
}

export async function acpRemoteTerminalOpen(params: {
  deviceId: string;
  project: string;
  worktree?: string;
  thread?: string;
  cols?: number;
  rows?: number;
  title?: string;
}): Promise<RemoteTerminalSnapshotDto> {
  if (!isTauriRuntime()) {
    return {
      ...emptyRemoteTerminalSnapshot('', params.deviceId, params.project, params.cols, params.rows),
      error: 'Remote terminals require the native desktop or Android app',
      errorCode: 'no_terminals',
    };
  }
  return invoke<RemoteTerminalSnapshotDto>('acp_remote_terminal_open', {
    deviceId: params.deviceId,
    project: params.project,
    ...(params.worktree ? { worktree: params.worktree } : {}),
    ...(params.thread ? { thread: params.thread } : {}),
    ...(params.cols != null ? { cols: params.cols } : {}),
    ...(params.rows != null ? { rows: params.rows } : {}),
    ...(params.title ? { title: params.title } : {}),
  });
}

export async function acpRemoteTerminalInput(params: {
  sessionId: string;
  data?: string;
  keyName?: string;
  modifiers?: PtyKeyModifiersDto;
  isPaste?: boolean;
}): Promise<CodeOkDto> {
  if (!isTauriRuntime()) {
    return { ok: false };
  }
  return invoke<CodeOkDto>('acp_remote_terminal_input', params);
}

export async function acpRemoteTerminalResize(
  sessionId: string,
  cols: number,
  rows: number,
): Promise<RemoteTerminalSnapshotDto> {
  if (!isTauriRuntime()) {
    return emptyRemoteTerminalSnapshot(sessionId, '', '', cols, rows);
  }
  return invoke<RemoteTerminalSnapshotDto>('acp_remote_terminal_resize', {
    sessionId,
    cols,
    rows,
  });
}

export async function acpRemoteTerminalSnapshot(
  sessionId: string,
): Promise<RemoteTerminalSnapshotDto> {
  if (!isTauriRuntime()) {
    return emptyRemoteTerminalSnapshot(sessionId, '', '');
  }
  return invoke<RemoteTerminalSnapshotDto>('acp_remote_terminal_snapshot', { sessionId });
}

export async function acpRemoteTerminalClose(sessionId: string): Promise<CodeOkDto> {
  if (!isTauriRuntime()) {
    return { ok: false };
  }
  return invoke<CodeOkDto>('acp_remote_terminal_close', { sessionId });
}

export function subscribeRemoteTerminalOutput(
  cb: (snap: RemoteTerminalSnapshotDto) => void,
): () => void {
  if (!isTauriRuntime()) return () => {};
  let unlisten: UnlistenFn | null = null;
  let cancelled = false;
  void listen<RemoteTerminalSnapshotDto>('brulion://remote-terminal-output', (ev) => {
    if (!cancelled && ev.payload) cb(ev.payload);
  })
    .then((fn) => {
      if (cancelled) safeUnlisten(fn);
      else unlisten = fn;
    })
    .catch(() => {});
  return () => {
    cancelled = true;
    const current = unlisten;
    unlisten = null;
    safeUnlisten(current);
  };
}

export async function semanticModelsStatus(): Promise<SemanticModelsStatusDto> {
  if (!isTauriRuntime()) {
    return { runtimeAvailable: false, modelsDir: '', models: [] };
  }
  try {
    const res = await invoke<Partial<SemanticModelsStatusDto>>('semantic_models_status');
    return {
      runtimeAvailable: Boolean(res?.runtimeAvailable),
      ...(typeof res?.runtimePath === 'string' ? { runtimePath: res.runtimePath } : {}),
      modelsDir: typeof res?.modelsDir === 'string' ? res.modelsDir : '',
      models: Array.isArray(res?.models) ? res.models : [],
    };
  } catch {
    return { runtimeAvailable: false, modelsDir: '', models: [] };
  }
}

export async function semanticModelDownload(modelId?: string): Promise<LocalModelProgressDto> {
  if (!isTauriRuntime()) {
    return {
      kind: 'semantic',
      modelId: modelId ?? 'multilingual-e5-small',
      status: 'error',
      receivedBytes: 0,
      totalBytes: 0,
      percent: 0,
      error: MEDIA_SEMANTIC_NATIVE_ONLY_MSG,
    };
  }
  return invoke<LocalModelProgressDto>('semantic_model_download', modelId ? { modelId } : {});
}

export async function semanticModelPause(modelId?: string): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke<boolean>('semantic_model_pause', modelId ? { modelId } : {});
}

export async function semanticModelDelete(modelId?: string): Promise<SemanticModelsStatusDto> {
  if (!isTauriRuntime()) return { runtimeAvailable: false, modelsDir: '', models: [] };
  return invoke<SemanticModelsStatusDto>('semantic_model_delete', modelId ? { modelId } : {});
}

export async function speechModelsStatus(): Promise<SpeechModelsStatusDto> {
  if (!isTauriRuntime()) {
    return {
      runtimeAvailable: false,
      recommendedThreads: 4,
      languages: ['auto', 'en', 'pl', 'de'],
      modelsDir: '',
      models: [],
    };
  }
  try {
    const res = await invoke<Partial<SpeechModelsStatusDto>>('speech_models_status');
    return {
      runtimeAvailable: Boolean(res?.runtimeAvailable),
      ...(typeof res?.runtimePath === 'string' ? { runtimePath: res.runtimePath } : {}),
      recommendedThreads: typeof res?.recommendedThreads === 'number' ? res.recommendedThreads : 4,
      languages: Array.isArray(res?.languages) ? res.languages : ['auto', 'en', 'pl', 'de'],
      modelsDir: typeof res?.modelsDir === 'string' ? res.modelsDir : '',
      models: Array.isArray(res?.models) ? res.models : [],
    };
  } catch {
    return {
      runtimeAvailable: false,
      recommendedThreads: 4,
      languages: ['auto', 'en', 'pl', 'de'],
      modelsDir: '',
      models: [],
    };
  }
}

export async function speechModelDownload(modelId: string): Promise<LocalModelProgressDto> {
  if (!isTauriRuntime()) {
    return {
      kind: 'speech',
      modelId,
      status: 'error',
      receivedBytes: 0,
      totalBytes: 0,
      percent: 0,
      error: MEDIA_SEMANTIC_NATIVE_ONLY_MSG,
    };
  }
  return invoke<LocalModelProgressDto>('speech_model_download', { modelId });
}

export async function speechModelPause(modelId: string): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke<boolean>('speech_model_pause', { modelId });
}

export async function speechModelDelete(modelId: string): Promise<SpeechModelsStatusDto> {
  if (!isTauriRuntime()) {
    return {
      runtimeAvailable: false,
      recommendedThreads: 4,
      languages: ['auto', 'en', 'pl', 'de'],
      modelsDir: '',
      models: [],
    };
  }
  return invoke<SpeechModelsStatusDto>('speech_model_delete', { modelId });
}

export async function speechTranscribeFile(options: {
  path: string;
  language?: string;
  modelId?: string;
  saveToNote?: boolean;
}): Promise<SpeechTranscribeResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      path: options.path,
      language: options.language ?? 'auto',
      modelId: options.modelId ?? 'whisper-small',
      text: '',
      segments: [],
      error: MEDIA_SEMANTIC_NATIVE_ONLY_MSG,
    };
  }
  return invoke<SpeechTranscribeResultDto>('speech_transcribe_file', {
    path: options.path,
    ...(options.language ? { language: options.language } : {}),
    ...(options.modelId ? { modelId: options.modelId } : {}),
    ...(typeof options.saveToNote === 'boolean' ? { saveToNote: options.saveToNote } : {}),
  });
}

export async function speechDictationStart(options?: {
  language?: string;
  modelId?: string;
  sampleRate?: number;
}): Promise<DictationSessionStartDto> {
  if (!isTauriRuntime()) {
    return {
      sessionId: '',
      language: options?.language ?? 'auto',
      modelId: options?.modelId ?? 'whisper-small',
      runtimeAvailable: false,
      modelInstalled: false,
      sampleRate: options?.sampleRate ?? 16000,
    };
  }
  return invoke<DictationSessionStartDto>('speech_dictation_start', {
    ...(options?.language ? { language: options.language } : {}),
    ...(options?.modelId ? { modelId: options.modelId } : {}),
    ...(typeof options?.sampleRate === 'number' ? { sampleRate: options.sampleRate } : {}),
  });
}

export async function speechDictationPushPcm(
  sessionId: string,
  pcmF32B64: string,
): Promise<DictationUpdateDto> {
  if (!isTauriRuntime()) {
    return {
      sessionId,
      active: false,
      language: 'auto',
      committed: '',
      provisional: '',
      text: '',
      level: 0,
      recordedMs: 0,
    };
  }
  return invoke<DictationUpdateDto>('speech_dictation_push_pcm', { sessionId, pcmF32B64 });
}

export async function speechDictationStop(sessionId: string): Promise<DictationUpdateDto> {
  if (!isTauriRuntime()) {
    return {
      sessionId,
      active: false,
      language: 'auto',
      committed: '',
      provisional: '',
      text: '',
      level: 0,
      recordedMs: 0,
    };
  }
  return invoke<DictationUpdateDto>('speech_dictation_stop', { sessionId });
}

export function subscribeLocalModelProgress(
  cb: (ev: LocalModelProgressDto) => void,
): () => void {
  if (!isTauriRuntime()) return () => {};
  let unlisten: UnlistenFn | null = null;
  let cancelled = false;
  void listen<LocalModelProgressDto>('brulion://local-model-progress', (ev) => {
    if (!cancelled && ev.payload) cb(ev.payload);
  })
    .then((fn) => {
      if (cancelled) safeUnlisten(fn);
      else unlisten = fn;
    })
    .catch(() => {});
  return () => {
    cancelled = true;
    const current = unlisten;
    unlisten = null;
    safeUnlisten(current);
  };
}

export function subscribeAiStream(cb: (ev: AiStreamEventDto) => void): () => void {
  if (!isTauriRuntime()) return () => {};
  let unlisten: UnlistenFn | null = null;
  let cancelled = false;
  void listen<AiStreamEventDto>('brulion://ai-stream', (ev) => {
    if (!cancelled && ev.payload) cb(ev.payload);
  })
    .then((fn) => {
      if (cancelled) safeUnlisten(fn);
      else unlisten = fn;
    })
    .catch(() => {});
  return () => {
    cancelled = true;
    const current = unlisten;
    unlisten = null;
    safeUnlisten(current);
  };
}

export function subscribeSpeechProgress(cb: (ev: SpeechProgressEventDto) => void): () => void {
  if (!isTauriRuntime()) return () => {};
  let unlisten: UnlistenFn | null = null;
  let cancelled = false;
  void listen<SpeechProgressEventDto>('brulion://speech-progress', (ev) => {
    if (!cancelled && ev.payload) cb(ev.payload);
  })
    .then((fn) => {
      if (cancelled) safeUnlisten(fn);
      else unlisten = fn;
    })
    .catch(() => {});
  return () => {
    cancelled = true;
    const current = unlisten;
    unlisten = null;
    safeUnlisten(current);
  };
}

export function subscribeDictationUpdate(cb: (ev: DictationUpdateDto) => void): () => void {
  if (!isTauriRuntime()) return () => {};
  let unlisten: UnlistenFn | null = null;
  let cancelled = false;
  void listen<DictationUpdateDto>('brulion://dictation-update', (ev) => {
    if (!cancelled && ev.payload) cb(ev.payload);
  })
    .then((fn) => {
      if (cancelled) safeUnlisten(fn);
      else unlisten = fn;
    })
    .catch(() => {});
  return () => {
    cancelled = true;
    const current = unlisten;
    unlisten = null;
    safeUnlisten(current);
  };
}

export async function pickLocalFile(options?: {
  title?: string;
  extensions?: string[];
  filterName?: string;
}): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const dialogOptions: {
    directory: false;
    multiple: false;
    title?: string;
    filters?: Array<{ name: string; extensions: string[] }>;
  } = {
    directory: false,
    multiple: false,
  };
  if (options?.title) {
    dialogOptions.title = options.title;
  }
  if (options?.extensions && options.extensions.length > 0) {
    dialogOptions.filters = [
      {
        name: options.filterName ?? 'Files',
        extensions: options.extensions,
      },
    ];
  }
  try {
    const selected = await invoke<string | string[] | null>('plugin:dialog|open', {
      options: dialogOptions,
    });
    if (typeof selected === 'string' && selected.trim().length > 0) {
      return selected.trim();
    }
    if (Array.isArray(selected) && typeof selected[0] === 'string' && selected[0].trim().length > 0) {
      return selected[0].trim();
    }
    return null;
  } catch {
    return null;
  }
}

// ---------------------------------------------------------------------------
// Milestone 9B: Reactive Vault Rules, `brulion://` URI Automation,
// Native Extension Macro/Question VM, MCP Server Supervisor & Chat Hooks Server
// ---------------------------------------------------------------------------

export type VaultRuleTriggerKind =
  | 'note_created'
  | 'note_edited'
  | 'tag_added'
  | 'task_completed'
  | 'app_start';

export type VaultRuleActionKind =
  | 'append_daily'
  | 'append_to_page'
  | 'add_tag'
  | 'create_task'
  | 'run_ai_prompt'
  | 'run_extension_command'
  | 'notify';

export interface VaultAutomationRuleDto {
  id: string;
  name: string;
  enabled: boolean;
  trigger: VaultRuleTriggerKind;
  filterFolder: string;
  filterTag: string;
  filterContains: string;
  action: VaultRuleActionKind;
  actionTarget: string;
  actionPayload: string;
  cooldownSeconds: number;
  runCount: number;
  lastTriggeredAt: string;
  lastStatus: string;
  lastError: string;
}

export interface VaultAutomationRuleInput {
  id?: string | null;
  name: string;
  enabled: boolean;
  trigger: VaultRuleTriggerKind;
  filterFolder?: string;
  filterTag?: string;
  filterContains?: string;
  action: VaultRuleActionKind;
  actionTarget?: string;
  actionPayload?: string;
  cooldownSeconds?: number;
}

export interface VaultAutomationRuleListDto {
  rules: VaultAutomationRuleDto[];
  backgroundLoopActive: boolean;
  lastScheduleCheckAt: string;
}

export interface VaultEventInput {
  trigger: VaultRuleTriggerKind;
  pagePath?: string;
  pageTitle?: string;
  tag?: string;
  text?: string;
}

export interface VaultRuleFireResultDto {
  ruleId: string;
  ruleName: string;
  trigger: VaultRuleTriggerKind;
  action: VaultRuleActionKind;
  ok: boolean;
  targetPath: string;
  summary: string;
  timestampMs: number;
}

export interface AutomationUriStatusDto {
  policy: 'ask' | 'key' | 'off';
  hasKey: boolean;
  key: string;
  vaultPath: string;
}

export interface AutomationUriBuildInput {
  action: string;
  page?: string;
  title?: string;
  heading?: string;
  text?: string;
  remind?: string;
  includeKey?: boolean;
}

export interface AutomationUriBuildResultDto {
  uri: string;
  redactedUri: string;
}

export interface AutomationUriPreviewDto {
  ok: boolean;
  action: string;
  verdict: 'allow' | 'confirm' | 'refuse';
  targetPath: string;
  previewText: string;
  line: number | null;
  error: string;
  redactedUri: string;
}

export interface AutomationUriExecuteDto {
  ok: boolean;
  action: string;
  path: string;
  line: number | null;
  routeJson: string;
  message: string;
}

export interface ExtMacroEvalResultDto {
  ok: boolean;
  text: string;
  state: 'ok' | 'off' | 'error' | 'unknown';
  error?: string;
}

export interface McpSupervisorStatusDto {
  available: boolean;
  enabled: boolean;
  state: 'off' | 'starting' | 'running' | 'restarting' | 'error';
  port: number;
  publicUrl: string;
  endpoint: string;
  readOnly: boolean;
  hasPassword: boolean;
  vaultPath: string;
  failures: number;
  maxFailures: number;
  nextRestartDelayMs: number;
  cliCommandPreview: string;
  error: string;
  log: string[];
}

export interface McpSupervisorConfigInput {
  enabled?: boolean;
  port?: number;
  publicUrl?: string;
  readOnly?: boolean;
  password?: string;
  clearPassword?: boolean;
}

export interface HookServerStatusDto {
  available: boolean;
  enabled: boolean;
  state: 'off' | 'starting' | 'running' | 'error';
  address: 'local' | 'tailnet';
  port: number;
  publicUrl: string;
  baseUrl: string;
  tailnetName: string;
  tokenEnvVar: string;
  maskedToken: string;
  revealedToken?: string;
  cliCommandPreview: string;
  error: string;
  log: string[];
}

export interface HookServerConfigInput {
  enabled?: boolean;
  address?: 'local' | 'tailnet';
  port?: number;
  publicUrl?: string;
}

const DEFAULT_VAULT_RULES_LIST: VaultAutomationRuleListDto = {
  rules: [],
  backgroundLoopActive: false,
  lastScheduleCheckAt: '',
};

const DEFAULT_AUTOMATION_URI_STATUS: AutomationUriStatusDto = {
  policy: 'ask',
  hasKey: false,
  key: '',
  vaultPath: '',
};

const DEFAULT_MCP_SUPERVISOR_STATUS: McpSupervisorStatusDto = {
  available: false,
  enabled: false,
  state: 'off',
  port: 8780,
  publicUrl: '',
  endpoint: 'http://127.0.0.1:8780/mcp',
  readOnly: false,
  hasPassword: false,
  vaultPath: '',
  failures: 0,
  maxFailures: 5,
  nextRestartDelayMs: 0,
  cliCommandPreview: '',
  error: '',
  log: [],
};

const DEFAULT_HOOK_SERVER_STATUS: HookServerStatusDto = {
  available: false,
  enabled: false,
  state: 'off',
  address: 'local',
  port: 8791,
  publicUrl: '',
  baseUrl: 'http://127.0.0.1:8791',
  tailnetName: '',
  tokenEnvVar: 'BRULION_APP_HOOK_TOKEN',
  maskedToken: '',
  cliCommandPreview: '',
  error: '',
  log: [],
};

function normalizeVaultRulesList(
  raw: Partial<VaultAutomationRuleListDto> | null | undefined,
): VaultAutomationRuleListDto {
  if (!raw) return { ...DEFAULT_VAULT_RULES_LIST, rules: [] };
  return {
    ...DEFAULT_VAULT_RULES_LIST,
    ...raw,
    rules: Array.isArray(raw.rules) ? raw.rules : [],
  };
}

function normalizeAutomationUriStatus(
  raw: Partial<AutomationUriStatusDto> | null | undefined,
): AutomationUriStatusDto {
  if (!raw) return { ...DEFAULT_AUTOMATION_URI_STATUS };
  return {
    ...DEFAULT_AUTOMATION_URI_STATUS,
    ...raw,
  };
}

function normalizeMcpStatus(
  raw: Partial<McpSupervisorStatusDto> | null | undefined,
): McpSupervisorStatusDto {
  if (!raw) return { ...DEFAULT_MCP_SUPERVISOR_STATUS, log: [] };
  return {
    ...DEFAULT_MCP_SUPERVISOR_STATUS,
    ...raw,
    log: Array.isArray(raw.log) ? raw.log : [],
  };
}

function normalizeHookServerStatus(
  raw: Partial<HookServerStatusDto> | null | undefined,
): HookServerStatusDto {
  if (!raw) return { ...DEFAULT_HOOK_SERVER_STATUS, log: [] };
  return {
    ...DEFAULT_HOOK_SERVER_STATUS,
    ...raw,
    log: Array.isArray(raw.log) ? raw.log : [],
  };
}

export async function automationRulesList(): Promise<VaultAutomationRuleListDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserListVaultRules();
    }
    return { ...DEFAULT_VAULT_RULES_LIST, rules: [] };
  }
  const raw = await invoke<Partial<VaultAutomationRuleListDto> | undefined>(
    'automation_rules_list',
    {},
  );
  return normalizeVaultRulesList(raw);
}

export async function automationRulesSave(
  rule: VaultAutomationRuleInput,
): Promise<VaultAutomationRuleDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserSaveVaultRule(rule);
    }
    return {
      id: rule.id || `rule-preview-${Date.now()}`,
      name: rule.name,
      enabled: rule.enabled,
      trigger: rule.trigger,
      filterFolder: rule.filterFolder ?? '',
      filterTag: rule.filterTag ?? '',
      filterContains: rule.filterContains ?? '',
      action: rule.action,
      actionTarget: rule.actionTarget ?? '',
      actionPayload: rule.actionPayload ?? '',
      cooldownSeconds: rule.cooldownSeconds ?? 0,
      runCount: 0,
      lastTriggeredAt: '',
      lastStatus: 'idle',
      lastError: '',
    };
  }
  return invoke<VaultAutomationRuleDto>('automation_rules_save', { rule });
}

export async function automationRulesDelete(id: string): Promise<{ ok: boolean }> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserDeleteVaultRule(id);
    }
    return { ok: true };
  }
  const res = await invoke<{ ok: boolean } | undefined>('automation_rules_delete', { id });
  return { ok: Boolean(res?.ok) };
}

export async function automationRulesTestFire(
  id: string,
  sampleEvent?: VaultEventInput,
): Promise<VaultRuleFireResultDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserTestFireVaultRule(id, sampleEvent);
    }
    return {
      ruleId: id,
      ruleName: id,
      trigger: sampleEvent?.trigger ?? 'note_edited',
      action: 'notify',
      ok: true,
      targetPath: sampleEvent?.pagePath ?? '',
      summary: 'Preview test fire',
      timestampMs: Date.now(),
    };
  }
  return invoke<VaultRuleFireResultDto>('automation_rules_test_fire', {
    id,
    ...(sampleEvent ? { sampleEvent } : {}),
  });
}

export async function automationRulesDispatchEvent(
  event: VaultEventInput,
): Promise<VaultRuleFireResultDto[]> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserFireVaultEvent(event);
    }
    return [];
  }
  const res = await invoke<VaultRuleFireResultDto[] | undefined>(
    'automation_rules_dispatch_event',
    { event },
  );
  return Array.isArray(res) ? res : [];
}

export async function automationUriStatus(): Promise<AutomationUriStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_AUTOMATION_URI_STATUS };
  const raw = await invoke<Partial<AutomationUriStatusDto> | undefined>(
    'automation_uri_status',
    {},
  );
  return normalizeAutomationUriStatus(raw);
}

export async function automationUriSetPolicy(
  policy: 'ask' | 'key' | 'off',
): Promise<AutomationUriStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_AUTOMATION_URI_STATUS, policy };
  const raw = await invoke<Partial<AutomationUriStatusDto> | undefined>(
    'automation_uri_set_policy',
    { policy },
  );
  return normalizeAutomationUriStatus(raw);
}

export async function automationUriKeyAction(
  action: 'create' | 'renew' | 'remove',
): Promise<AutomationUriStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_AUTOMATION_URI_STATUS };
  const raw = await invoke<Partial<AutomationUriStatusDto> | undefined>(
    'automation_uri_key_action',
    { action },
  );
  return normalizeAutomationUriStatus(raw);
}

export async function automationUriBuild(
  input: AutomationUriBuildInput,
): Promise<AutomationUriBuildResultDto> {
  if (!isTauriRuntime()) {
    const params = new URLSearchParams();
    if (input.page) params.set('page', input.page);
    if (input.title) params.set('title', input.title);
    if (input.heading) params.set('heading', input.heading);
    if (input.text) params.set('text', input.text);
    if (input.remind) params.set('remind', input.remind);
    const qs = params.toString();
    const uri = `brulion://${input.action}${qs ? `?${qs}` : ''}`;
    return { uri, redactedUri: uri };
  }
  const raw = await invoke<AutomationUriBuildResultDto | undefined>('automation_uri_build', {
    input,
  });
  return raw ?? { uri: `brulion://${input.action}`, redactedUri: `brulion://${input.action}` };
}

export async function automationUriPreview(uri: string): Promise<AutomationUriPreviewDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      action: '',
      verdict: 'refuse',
      targetPath: '',
      previewText: '',
      line: null,
      error: 'Available in desktop/Android app',
      redactedUri: uri,
    };
  }
  const raw = await invoke<AutomationUriPreviewDto | undefined>('automation_uri_preview', { uri });
  return (
    raw ?? {
      ok: false,
      action: '',
      verdict: 'refuse',
      targetPath: '',
      previewText: '',
      line: null,
      error: 'Preview unavailable',
      redactedUri: uri,
    }
  );
}

export async function automationUriExecute(
  uri: string,
  confirmed: boolean,
): Promise<AutomationUriExecuteDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      action: '',
      path: '',
      line: null,
      routeJson: '{}',
      message: 'Available in desktop/Android app',
    };
  }
  const raw = await invoke<AutomationUriExecuteDto | undefined>('automation_uri_execute', {
    uri,
    confirmed,
  });
  return (
    raw ?? {
      ok: false,
      action: '',
      path: '',
      line: null,
      routeJson: '{}',
      message: 'Execution unavailable',
    }
  );
}

export async function extVmEvalMacro(
  extensionId: string,
  macroName: string,
  args?: string,
  pagePath?: string,
): Promise<ExtMacroEvalResultDto> {
  if (!isTauriRuntime()) {
    return { ok: false, text: '', state: 'unknown', error: 'Native VM unavailable' };
  }
  const raw = await invoke<ExtMacroEvalResultDto | undefined>('ext_vm_eval_macro', {
    extensionId,
    macroName,
    arguments: args ?? '',
    pagePath,
  });
  return raw ?? { ok: false, text: '', state: 'unknown' };
}

export async function extVmAnswerQuestion(payload: {
  callId: number;
  isWasm?: boolean;
  cancelled?: boolean;
  answer?: unknown;
}): Promise<ExtCommandResultDto> {
  if (!isTauriRuntime()) return failedExtCommand('Native VM unavailable');
  try {
    return normalizeExtCommandResult(
      await invoke<Partial<ExtCommandResultDto>>('ext_vm_answer_question', payload),
    );
  } catch (err) {
    return failedExtCommand(extractNativeErrorMessage(err));
  }
}

export async function mcpSupervisorStatus(): Promise<McpSupervisorStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_MCP_SUPERVISOR_STATUS, log: [] };
  const raw = await invoke<Partial<McpSupervisorStatusDto> | undefined>(
    'mcp_supervisor_status',
    {},
  );
  return normalizeMcpStatus(raw);
}

export async function mcpSupervisorConfigure(
  input: McpSupervisorConfigInput,
): Promise<McpSupervisorStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_MCP_SUPERVISOR_STATUS, log: [] };
  const raw = await invoke<Partial<McpSupervisorStatusDto> | undefined>(
    'mcp_supervisor_configure',
    { input },
  );
  return normalizeMcpStatus(raw);
}

export async function mcpSupervisorRestart(): Promise<McpSupervisorStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_MCP_SUPERVISOR_STATUS, log: [] };
  const raw = await invoke<Partial<McpSupervisorStatusDto> | undefined>(
    'mcp_supervisor_restart',
    {},
  );
  return normalizeMcpStatus(raw);
}

export async function mcpSupervisorClearLog(): Promise<McpSupervisorStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_MCP_SUPERVISOR_STATUS, log: [] };
  const raw = await invoke<Partial<McpSupervisorStatusDto> | undefined>(
    'mcp_supervisor_clear_log',
    {},
  );
  return normalizeMcpStatus(raw);
}

export async function hookServerStatus(): Promise<HookServerStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_HOOK_SERVER_STATUS, log: [] };
  const raw = await invoke<Partial<HookServerStatusDto> | undefined>('hook_server_status', {});
  return normalizeHookServerStatus(raw);
}

export async function hookServerConfigure(
  input: HookServerConfigInput,
): Promise<HookServerStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_HOOK_SERVER_STATUS, log: [] };
  const raw = await invoke<Partial<HookServerStatusDto> | undefined>('hook_server_configure', {
    input,
  });
  return normalizeHookServerStatus(raw);
}

export async function hookServerRestart(): Promise<HookServerStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_HOOK_SERVER_STATUS, log: [] };
  const raw = await invoke<Partial<HookServerStatusDto> | undefined>('hook_server_restart', {});
  return normalizeHookServerStatus(raw);
}

export async function hookServerRotateToken(): Promise<HookServerStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_HOOK_SERVER_STATUS, log: [] };
  const raw = await invoke<Partial<HookServerStatusDto> | undefined>(
    'hook_server_rotate_token',
    {},
  );
  return normalizeHookServerStatus(raw);
}

export async function hookServerClearLog(): Promise<HookServerStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_HOOK_SERVER_STATUS, log: [] };
  const raw = await invoke<Partial<HookServerStatusDto> | undefined>('hook_server_clear_log', {});
  return normalizeHookServerStatus(raw);
}

export function subscribeAutomationRuleFired(
  cb: (ev: VaultRuleFireResultDto) => void,
): () => void {
  if (!isTauriRuntime()) return () => {};
  let unlisten: UnlistenFn | null = null;
  let cancelled = false;
  void listen<VaultRuleFireResultDto>('brulion://automation-rule-fired', (ev) => {
    if (!cancelled && ev.payload) cb(ev.payload);
  })
    .then((fn) => {
      if (cancelled) safeUnlisten(fn);
      else unlisten = fn;
    })
    .catch(() => {});
  return () => {
    cancelled = true;
    const current = unlisten;
    unlisten = null;
    safeUnlisten(current);
  };
}

export function subscribeScheduleRan(
  cb: (ev: { ruleId: string; ok: boolean; outputPagePath: string; message: string }) => void,
): () => void {
  if (!isTauriRuntime()) return () => {};
  let unlisten: UnlistenFn | null = null;
  let cancelled = false;
  void listen<{ ruleId: string; ok: boolean; outputPagePath: string; message: string }>(
    'brulion://schedule-ran',
    (ev) => {
      if (!cancelled && ev.payload) cb(ev.payload);
    },
  )
    .then((fn) => {
      if (cancelled) safeUnlisten(fn);
      else unlisten = fn;
    })
    .catch(() => {});
  return () => {
    cancelled = true;
    const current = unlisten;
    unlisten = null;
    safeUnlisten(current);
  };
}

export function subscribeMcpStatus(cb: (ev: McpSupervisorStatusDto) => void): () => void {
  if (!isTauriRuntime()) return () => {};
  let unlisten: UnlistenFn | null = null;
  let cancelled = false;
  void listen<Partial<McpSupervisorStatusDto>>('brulion://mcp-status', (ev) => {
    if (!cancelled && ev.payload) cb(normalizeMcpStatus(ev.payload));
  })
    .then((fn) => {
      if (cancelled) safeUnlisten(fn);
      else unlisten = fn;
    })
    .catch(() => {});
  return () => {
    cancelled = true;
    const current = unlisten;
    unlisten = null;
    safeUnlisten(current);
  };
}

export function subscribeHookServerStatus(cb: (ev: HookServerStatusDto) => void): () => void {
  if (!isTauriRuntime()) return () => {};
  let unlisten: UnlistenFn | null = null;
  let cancelled = false;
  void listen<Partial<HookServerStatusDto>>('brulion://hook-server-status', (ev) => {
    if (!cancelled && ev.payload) cb(normalizeHookServerStatus(ev.payload));
  })
    .then((fn) => {
      if (cancelled) safeUnlisten(fn);
      else unlisten = fn;
    })
    .catch(() => {});
  return () => {
    cancelled = true;
    const current = unlisten;
    unlisten = null;
    safeUnlisten(current);
  };
}

// ---------------------------------------------------------------------------
// Milestone 10A — Interactive PTY Terminal, Extended Code Mode Git/Tools,
// Document Scanner (`brulion-docscan`), and Real PDF Renderer/Search/Highlights
// ---------------------------------------------------------------------------

export interface PtySessionInfoDto {
  sessionId: string;
  projectId: string;
  title: string;
  cwd: string;
  shell: string;
  cols: number;
  rows: number;
  running: boolean;
  exitCode?: number | null;
  usesPty: boolean;
  altScreen: boolean;
}

export interface PtySpanDto {
  text: string;
  fg?: string;
  bg?: string;
  bold?: boolean;
  dim?: boolean;
  italic?: boolean;
  underline?: boolean;
  inverse?: boolean;
  strike?: boolean;
}

export interface PtyLinkDto {
  kind: 'url' | 'file';
  text: string;
  target: string;
  startCol: number;
  endCol: number;
  line?: number;
  column?: number;
}

export interface PtyRowDto {
  index: number;
  text: string;
  spans: PtySpanDto[];
  links?: PtyLinkDto[];
}

export interface PtyScreenSnapshotDto {
  sessionId: string;
  projectId: string;
  title: string;
  cwd: string;
  cols: number;
  rows: number;
  running: boolean;
  exitCode?: number | null;
  usesPty: boolean;
  altScreen: boolean;
  cursorRow: number;
  cursorCol: number;
  cursorVisible: boolean;
  cursorShape: 'block' | 'underline' | 'bar';
  historySize: number;
  historyRows: PtyRowDto[];
  screenRows: PtyRowDto[];
}

export interface PtySearchHitDto {
  line: number;
  startCol: number;
  endCol: number;
  snippet: string;
}

export interface PtySearchResultDto {
  sessionId: string;
  query: string;
  total: number;
  hits: PtySearchHitDto[];
}

export interface PtyKeyModifiersDto {
  shift?: boolean;
  ctrl?: boolean;
  alt?: boolean;
  meta?: boolean;
}

export interface GitRemoteOpResultDto {
  ok: boolean;
  op: string;
  output: string;
  status: GitStatusDto;
}

export interface GitStashEntryDto {
  stashRef: string;
  branch: string;
  message: string;
  date: string;
}

export interface GitStashResultDto {
  ok: boolean;
  message: string;
  stashes: GitStashEntryDto[];
  status: GitStatusDto;
}

export interface HighlightTokenDto {
  start: number;
  end: number;
  kind: string;
}

export interface DiffHunkLineDto {
  kind: 'context' | 'add' | 'del' | 'meta';
  oldLine?: number | null;
  newLine?: number | null;
  text: string;
  tokens?: HighlightTokenDto[];
}

export interface GitDiffBaseHunkDto {
  index: number;
  header: string;
  oldStart: number;
  oldCount: number;
  newStart: number;
  newCount: number;
  rawPatch: string;
  lines: DiffHunkLineDto[];
}

export interface GitDiffBaseDto {
  filePath: string;
  baseRef: string;
  staged: boolean;
  language: string;
  diffText: string;
  addedLines: number;
  removedLines: number;
  hunks: GitDiffBaseHunkDto[];
  branches: string[];
}

export interface GitWorktreeEntryDto {
  path: string;
  head: string;
  branch: string;
  isMain: boolean;
  bare: boolean;
  detached: boolean;
}

export interface GitWorktreesResultDto {
  ok: boolean;
  message: string;
  worktrees: GitWorktreeEntryDto[];
}

export interface GitPrItemDto {
  number: number;
  title: string;
  state: string;
  url: string;
  headRef: string;
  baseRef: string;
  isDraft: boolean;
  author: string;
}

export interface GitPrResultDto {
  ok: boolean;
  action: string;
  message: string;
  url?: string | null;
  draftedTitle?: string | null;
  draftedBody?: string | null;
  draftedCommit?: string | null;
  pullRequests: GitPrItemDto[];
  ghAvailable: boolean;
}

export interface CodeSearchMatchDto {
  path: string;
  line: number;
  column: number;
  length: number;
  text: string;
}

export interface CodeSearchResultDto {
  query: string;
  totalMatches: number;
  filesScanned: number;
  truncated: boolean;
  matches: CodeSearchMatchDto[];
}

export interface HighlightedLineDto {
  lineNumber: number;
  text: string;
  tokens?: HighlightTokenDto[];
}

export interface CodeHighlightedFileDto {
  path: string;
  language: string;
  totalLines: number;
  truncated: boolean;
  lines: HighlightedLineDto[];
}

export interface CodeThreadItemDto {
  path: string;
  title: string;
  project: string;
  section: 'pinned' | 'active' | 'snoozed' | 'settled' | 'archived' | string;
  settledAt?: string | null;
  snoozedUntil?: string | null;
  neverAutoSettle: boolean;
  updatedAtMs: number;
}

export interface CodeThreadsListDto {
  threads: CodeThreadItemDto[];
}

export interface CodeScriptEntryDto {
  id: string;
  name: string;
  command: string;
  source: string;
  previewUrl?: string;
  autoOpenPreview?: boolean;
}

export interface CodeScriptsResultDto {
  scripts: CodeScriptEntryDto[];
}

export interface CodeOpenPreviewResultDto {
  openedInApp: boolean;
  fallbackToExternal: boolean;
  url: string;
  windowLabel?: string;
}

export interface CodeIdeOptionDto {
  id: string;
  label: string;
  available: boolean;
}

export interface CodeOpenIdeResultDto {
  ok: boolean;
  ide: string;
  message: string;
  availableIdes: CodeIdeOptionDto[];
}

export interface NormalizedCornerDto {
  x: number;
  y: number;
}

export interface DocScanCornersDto {
  detected: boolean;
  corners: [NormalizedCornerDto, NormalizedCornerDto, NormalizedCornerDto, NormalizedCornerDto];
}

export interface DocScanProcessedPageDto {
  width: number;
  height: number;
  jpegDataUrl: string;
}

/** What a person set for a scanned page; what is left out is as the photo is. */
export interface DocScanPageOptions {
  /** Shares of the photo: top left, top right, bottom right, bottom left. */
  corners?: DocScanCornersDto['corners'];
  look?: 'original' | 'color' | 'document' | 'bw';
  /** Quarter turns clockwise. */
  rotationSteps?: number;
  brightness?: number;
  contrast?: number;
  /** The longest side of the result. */
  maxSide?: number;
}

export interface PdfTextSpanDto {
  text: string;
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface PdfRenderedPageDto {
  path: string;
  page: number;
  totalPages: number;
  width: number;
  height: number;
  imageDataUrl?: string | null;
  textSpans: PdfTextSpanDto[];
  plainText: string;
  outline: PdfOutlineEntryDto[];
  annotations: PdfAnnotationDto[];
}

export interface PdfSearchHitDto {
  page: number;
  index: number;
  snippet: string;
  matchStart: number;
  matchEnd: number;
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface PdfSearchResultDto {
  path: string;
  query: string;
  totalHits: number;
  hits: PdfSearchHitDto[];
}

const M10A_CODE_NATIVE_ONLY_MSG =
  'Code Mode terminal, git operations, and external IDE launch require the native Desktop or Android app.';

function emptyPtyScreenSnapshot(
  sessionId: string,
  cols: number,
  rows: number,
): PtyScreenSnapshotDto {
  return {
    sessionId,
    projectId: '',
    title: '',
    cwd: '',
    cols,
    rows,
    running: false,
    exitCode: null,
    usesPty: false,
    altScreen: false,
    cursorRow: 0,
    cursorCol: 0,
    cursorVisible: false,
    cursorShape: 'block',
    historySize: 0,
    historyRows: [],
    screenRows: [],
  };
}

export async function codePtySpawn(params: {
  projectId: string;
  shell?: string;
  command?: string;
  cols?: number;
  rows?: number;
  title?: string;
}): Promise<PtySessionInfoDto> {
  if (!isTauriRuntime()) {
    return {
      sessionId: '',
      projectId: params.projectId,
      title: params.title ?? 'Terminal',
      cwd: '',
      shell: params.shell ?? '',
      cols: params.cols ?? 100,
      rows: params.rows ?? 28,
      running: false,
      exitCode: null,
      usesPty: false,
      altScreen: false,
    };
  }
  return invoke<PtySessionInfoDto>('code_pty_spawn', params);
}

export async function codePtyInput(params: {
  sessionId: string;
  data?: string;
  keyName?: string;
  modifiers?: PtyKeyModifiersDto;
  isPaste?: boolean;
}): Promise<CodeOkDto> {
  if (!isTauriRuntime()) {
    return { ok: false };
  }
  return invoke<CodeOkDto>('code_pty_input', params);
}

export async function codePtyResize(
  sessionId: string,
  cols: number,
  rows: number,
): Promise<PtyScreenSnapshotDto> {
  if (!isTauriRuntime()) {
    return emptyPtyScreenSnapshot(sessionId, cols, rows);
  }
  return invoke<PtyScreenSnapshotDto>('code_pty_resize', { sessionId, cols, rows });
}

export async function codePtySnapshot(sessionId: string): Promise<PtyScreenSnapshotDto> {
  if (!isTauriRuntime()) {
    return emptyPtyScreenSnapshot(sessionId, 80, 24);
  }
  return invoke<PtyScreenSnapshotDto>('code_pty_snapshot', { sessionId });
}

export async function codePtySearch(
  sessionId: string,
  query: string,
  caseSensitive = false,
): Promise<PtySearchResultDto> {
  if (!isTauriRuntime()) {
    return { sessionId, query, total: 0, hits: [] };
  }
  return invoke<PtySearchResultDto>('code_pty_search', { sessionId, query, caseSensitive });
}

export async function codePtyClose(sessionId: string): Promise<CodeOkDto> {
  if (!isTauriRuntime()) {
    return { ok: false };
  }
  return invoke<CodeOkDto>('code_pty_close', { sessionId });
}

export async function codePtyList(projectId?: string): Promise<PtySessionInfoDto[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  return invoke<PtySessionInfoDto[]>('code_pty_list', projectId ? { projectId } : {});
}

export function subscribeTerminalOutput(cb: (snap: PtyScreenSnapshotDto) => void): () => void {
  if (!isTauriRuntime()) return () => {};
  let unlisten: UnlistenFn | null = null;
  let cancelled = false;
  void listen<PtyScreenSnapshotDto>('brulion://terminal-output', (ev) => {
    if (!cancelled && ev.payload) cb(ev.payload);
  })
    .then((fn) => {
      if (cancelled) safeUnlisten(fn);
      else unlisten = fn;
    })
    .catch(() => {});
  return () => {
    cancelled = true;
    const current = unlisten;
    unlisten = null;
    safeUnlisten(current);
  };
}

export async function codeGitRemoteOp(params: {
  projectId: string;
  op: 'fetch' | 'pull' | 'push';
  remote?: string;
  branch?: string;
  setUpstream?: boolean;
}): Promise<GitRemoteOpResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      op: params.op,
      output: M10A_CODE_NATIVE_ONLY_MSG,
      status: { ...DEFAULT_GIT_STATUS },
    };
  }
  return invoke<GitRemoteOpResultDto>('code_git_remote_op', params);
}

export async function codeGitStash(params: {
  projectId: string;
  action: 'list' | 'push' | 'apply' | 'pop' | 'drop';
  message?: string;
  stashRef?: string;
  includeUntracked?: boolean;
}): Promise<GitStashResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      message: M10A_CODE_NATIVE_ONLY_MSG,
      stashes: [],
      status: { ...DEFAULT_GIT_STATUS },
    };
  }
  return invoke<GitStashResultDto>('code_git_stash', params);
}

export async function codeGitDiffBase(params: {
  projectId: string;
  filePath: string;
  baseRef?: string;
  staged?: boolean;
}): Promise<GitDiffBaseDto> {
  if (!isTauriRuntime()) {
    return {
      filePath: params.filePath,
      baseRef: params.baseRef ?? 'HEAD',
      staged: Boolean(params.staged),
      language: 'text',
      diffText: '',
      addedLines: 0,
      removedLines: 0,
      hunks: [],
      branches: [],
    };
  }
  return invoke<GitDiffBaseDto>('code_git_diff_base', params);
}

export async function codeGitStageHunk(params: {
  projectId: string;
  patch: string;
  reverse?: boolean;
  cached?: boolean;
}): Promise<GitStatusDto> {
  if (!isTauriRuntime()) {
    return { ...DEFAULT_GIT_STATUS };
  }
  return invoke<GitStatusDto>('code_git_stage_hunk', params);
}

export async function codeGitWorktrees(params: {
  projectId: string;
  action: 'list' | 'add' | 'remove';
  path?: string;
  branch?: string;
  createBranch?: boolean;
  force?: boolean;
}): Promise<GitWorktreesResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      message: M10A_CODE_NATIVE_ONLY_MSG,
      worktrees: [],
    };
  }
  return invoke<GitWorktreesResultDto>('code_git_worktrees', params);
}

export async function codeGitClone(params: {
  url: string;
  destinationDir: string;
  name?: string;
}): Promise<CodeProjectDto> {
  if (!isTauriRuntime()) {
    throw new Error(M10A_CODE_NATIVE_ONLY_MSG);
  }
  return invoke<CodeProjectDto>('code_git_clone', params);
}

export async function codeGitPr(params: {
  projectId: string;
  action: 'list' | 'create' | 'publish' | 'draft_ai';
  title?: string;
  body?: string;
  baseBranch?: string;
  headBranch?: string;
  draft?: boolean;
  visibility?: 'private' | 'public';
}): Promise<GitPrResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      action: params.action,
      message: M10A_CODE_NATIVE_ONLY_MSG,
      url: null,
      draftedTitle: null,
      draftedBody: null,
      draftedCommit: null,
      pullRequests: [],
      ghAvailable: false,
    };
  }
  return invoke<GitPrResultDto>('code_git_pr', params);
}

export async function codeRepoSearch(params: {
  projectId: string;
  query: string;
  caseSensitive?: boolean;
  useRegex?: boolean;
  maxResults?: number;
}): Promise<CodeSearchResultDto> {
  if (!isTauriRuntime()) {
    return {
      query: params.query,
      totalMatches: 0,
      filesScanned: 0,
      truncated: false,
      matches: [],
    };
  }
  return invoke<CodeSearchResultDto>('code_repo_search', params);
}

export async function codeFileHighlight(
  projectId: string,
  relativePath: string,
): Promise<CodeHighlightedFileDto> {
  if (!isTauriRuntime()) {
    return {
      path: relativePath,
      language: 'text',
      totalLines: 0,
      truncated: false,
      lines: [],
    };
  }
  return invoke<CodeHighlightedFileDto>('code_file_highlight', { projectId, relativePath });
}

export async function codeThreadsList(projectFilter?: string): Promise<CodeThreadsListDto> {
  if (!isTauriRuntime()) {
    return { threads: [] };
  }
  return invoke<CodeThreadsListDto>(
    'code_threads_list',
    projectFilter ? { projectFilter } : {},
  );
}

export async function codeThreadsAction(params: {
  threadPath: string;
  action: 'settle' | 'unsettle' | 'snooze' | 'wake' | 'never_auto_settle';
  preset?: string;
  customUntil?: string;
  never?: boolean;
}): Promise<CodeThreadItemDto> {
  if (!isTauriRuntime()) {
    return {
      path: params.threadPath,
      title: '',
      project: '',
      section: 'active',
      settledAt: null,
      snoozedUntil: null,
      neverAutoSettle: Boolean(params.never),
      updatedAtMs: 0,
    };
  }
  return invoke<CodeThreadItemDto>('code_threads_action', params);
}

export async function codeScriptsLoad(projectId: string): Promise<CodeScriptsResultDto> {
  if (!isTauriRuntime()) {
    return { scripts: [] };
  }
  return invoke<CodeScriptsResultDto>('code_scripts_load', { projectId });
}

export async function codeScriptsSave(
  projectId: string,
  scripts: CodeScriptEntryDto[],
): Promise<CodeScriptsResultDto> {
  if (!isTauriRuntime()) {
    return { scripts: [] };
  }
  return invoke<CodeScriptsResultDto>('code_scripts_save', { projectId, scripts });
}

const INTERNAL_TAURI_HOSTS = new Set([
  'tauri.localhost',
  'ipc.localhost',
  'asset.localhost',
]);

function isInternalTauriHost(hostname: string): boolean {
  const lower = hostname.toLowerCase();
  if (INTERNAL_TAURI_HOSTS.has(lower)) {
    return true;
  }
  return (
    lower.endsWith('.tauri.localhost') ||
    lower.endsWith('.ipc.localhost') ||
    lower.endsWith('.asset.localhost')
  );
}

/**
 * Validates and normalizes a Code Mode script `previewUrl` strictly to `http://` or `https://`
 * URLs with a non-empty non-internal host, no control characters, and no raw whitespace.
 */
export function normalizeCodePreviewUrl(raw: string): string | null {
  if (typeof raw !== 'string') {
    return null;
  }
  // Reject ASCII C0/DEL and C1 control characters before trimming.
  for (let i = 0; i < raw.length; i += 1) {
    const code = raw.charCodeAt(i);
    if (code <= 0x1f || (code >= 0x7f && code <= 0x9f)) {
      return null;
    }
  }
  const trimmed = raw.trim();
  if (!trimmed || trimmed.length > 2048 || /\s/.test(trimmed)) {
    return null;
  }
  // WHATWG URL treats `http:///path` as host `path`; reject empty-authority triple-slash forms.
  if (/^https?:\/\/\//i.test(trimmed)) {
    return null;
  }
  try {
    const parsed = new URL(trimmed);
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
      return null;
    }
    if (!parsed.hostname || isInternalTauriHost(parsed.hostname)) {
      return null;
    }
    return parsed.toString();
  } catch {
    return null;
  }
}

/**
 * Opens a script's validated `http(s)` `previewUrl` in a dedicated, IPC-isolated in-app Tauri
 * desktop `WebviewWindow` (`code_open_preview_window`), falling back cleanly to the external
 * opener (`tauri-plugin-opener` on mobile/Android, `window.open(..., '_blank', 'noopener,noreferrer')`
 * on web/WASM). Rejects unsafe schemes and malformed URLs before invoking any native or browser API.
 */
export async function codeOpenPreviewWindow(
  url: string,
  title?: string,
): Promise<CodeOpenPreviewResultDto> {
  const normalized = normalizeCodePreviewUrl(url);
  if (!normalized) {
    throw new Error('Invalid preview URL: only http:// and https:// URLs with a host are allowed.');
  }

  if (isTauriRuntime()) {
    try {
      const payload = title && title.trim().length > 0 ? { url: normalized, title } : { url: normalized };
      const res = await invoke<CodeOpenPreviewResultDto>('code_open_preview_window', payload);
      if (res?.openedInApp) {
        return res;
      }
      const target = (res?.url ? normalizeCodePreviewUrl(res.url) : null) ?? normalized;
      await openExternalUrl(target);
      return {
        openedInApp: false,
        fallbackToExternal: true,
        url: target,
      };
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err ?? '');
      if (msg.includes('EINVAL')) {
        throw err;
      }
      await openExternalUrl(normalized);
      return {
        openedInApp: false,
        fallbackToExternal: true,
        url: normalized,
      };
    }
  }

  await openExternalUrl(normalized);
  return {
    openedInApp: false,
    fallbackToExternal: true,
    url: normalized,
  };
}

export async function codeOpenInIde(params: {
  projectId: string;
  ide?: string;
  relativePath?: string;
  line?: number;
}): Promise<CodeOpenIdeResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      ide: params.ide ?? '',
      message: M10A_CODE_NATIVE_ONLY_MSG,
      availableIdes: [],
    };
  }
  return invoke<CodeOpenIdeResultDto>('code_open_in_ide', params);
}

function dataUrlBytes(dataUrl: string): Uint8Array {
  const binary = atob(dataUrl.slice(dataUrl.indexOf(',') + 1));
  // (A loop: `Uint8Array.from` with a function takes thirty times as long, a quarter of a second.)
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i += 1) bytes[i] = binary.charCodeAt(i);
  return bytes;
}

/** The corners of the page on an upright photo. The browser has the same Rust code for it. */
export async function docscanDetectCorners(jpegDataUrl: string): Promise<DocScanCornersDto> {
  if (isTauriRuntime()) {
    return invoke<DocScanCornersDto>('docscan_detect_corners', { jpegDataUrl });
  }
  const bridge = getGlobalWasmBridge();
  if (bridge?.scanFindCorners) {
    return JSON.parse(bridge.scanFindCorners(dataUrlBytes(jpegDataUrl))) as DocScanCornersDto;
  }
  return {
    detected: false,
    corners: [
      { x: 0.06, y: 0.06 },
      { x: 0.94, y: 0.06 },
      { x: 0.94, y: 0.94 },
      { x: 0.06, y: 0.94 },
    ],
  };
}

/** A scanned page: straightened, in its look, turned. The thumbnail and the PDF are both made here. */
export async function docscanProcessPage(
  jpegDataUrl: string,
  options: DocScanPageOptions,
): Promise<{ jpegDataUrl: string }> {
  if (isTauriRuntime()) {
    return invoke<DocScanProcessedPageDto>('docscan_process_page', { jpegDataUrl, options });
  }
  const bridge = getGlobalWasmBridge();
  if (!bridge?.scanRenderPage) throw new Error(MEDIA_SEMANTIC_NATIVE_ONLY_MSG);
  const page = bridge.scanRenderPage(dataUrlBytes(jpegDataUrl), JSON.stringify(options));
  return { jpegDataUrl: `data:image/jpeg;base64,${bytesToBase64(page)}` };
}

/** The browser edition's PDF of the scanned pages, for a download. */
export async function docscanPagesPdf(jpegDataUrls: string[]): Promise<Uint8Array<ArrayBuffer>> {
  const bridge = getGlobalWasmBridge();
  if (!bridge?.scanPagesPdf) throw new Error(MEDIA_SEMANTIC_NATIVE_ONLY_MSG);
  return new Uint8Array(bridge.scanPagesPdf(jpegDataUrls.map(dataUrlBytes)));
}

export async function docscanSavePagesPdf(params: {
  jpegDataUrls: string[];
  outputName?: string;
  insertIntoPageId?: string;
}): Promise<DocScanToPdfResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      savedPath: '',
      pageCount: 0,
      sizeBytes: 0,
      markdownEmbed: '',
      error: MEDIA_SEMANTIC_NATIVE_ONLY_MSG,
    };
  }
  return invoke<DocScanToPdfResultDto>('docscan_save_pages_pdf', params);
}

export async function pdfRenderPage(
  relativePath: string,
  page: number,
  scale = 1.25,
): Promise<PdfRenderedPageDto> {
  if (!isTauriRuntime()) {
    return {
      path: relativePath,
      page,
      totalPages: 0,
      width: 0,
      height: 0,
      imageDataUrl: null,
      textSpans: [],
      plainText: '',
      outline: [],
      annotations: [],
    };
  }
  return invoke<PdfRenderedPageDto>('pdf_render_page', { relativePath, page, scale });
}

export async function pdfSearchText(
  relativePath: string,
  query: string,
  caseSensitive = false,
): Promise<PdfSearchResultDto> {
  if (!isTauriRuntime()) {
    return {
      path: relativePath,
      query,
      totalHits: 0,
      hits: [],
    };
  }
  return invoke<PdfSearchResultDto>('pdf_search_text', { relativePath, query, caseSensitive });
}

export async function pdfAddVisualAnnotation(params: {
  relativePath: string;
  page: number;
  kind: 'highlight' | 'note';
  text: string;
  author?: string;
  left: number;
  top: number;
  width: number;
  height: number;
  color?: 'yellow' | 'green' | 'blue' | 'pink';
}): Promise<PdfAddAnnotationResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      annotationsCount: 0,
      error: MEDIA_SEMANTIC_NATIVE_ONLY_MSG,
    };
  }
  return invoke<PdfAddAnnotationResultDto>('pdf_add_visual_annotation', params);
}

// ---------------------------------------------------------------------------
// Offline cache for pinned free-exercise-db exercise photos (Tauri asset
// protocol on desktop/Android, Cache Storage API in the browser).
// ---------------------------------------------------------------------------

export const PINNED_FREE_EXERCISE_DB_COMMIT = 'f00c92c7dcf1216a928a52c3706c7ce8e2f71ed5';
export const PINNED_FREE_EXERCISE_DB_PREFIX = `https://raw.githubusercontent.com/yuhonas/free-exercise-db/${PINNED_FREE_EXERCISE_DB_COMMIT}/exercises/`;
export const GYM_PHOTO_CACHE_NAME = 'brulion-gym-photos-v1';
export const GYM_PHOTO_CACHE_MAX_BYTES = 100 * 1024 * 1024;
export const GYM_PHOTO_MAX_BYTES = 5 * 1024 * 1024;

const GYM_PHOTO_MIN_BYTES = 32;
const GYM_PHOTO_TOUCH_INTERVAL_MS = 60_000;
const GYM_PHOTO_FOLDER_RE = /^[A-Za-z0-9_\-(),']{1,128}$/;
const GYM_PHOTO_FRAME_RE = /^[0-7]\.jpg$/;

export interface GymPhotoCacheResolveDto {
  cached: boolean;
  filePath?: string;
  fromCache: boolean;
  sizeBytes: number;
  error?: string;
}

export interface GymPhotoCacheStatusDto {
  count: number;
  totalBytes: number;
  maxBytes: number;
  cacheDir: string;
}

export interface GymPhotoCacheClearDto {
  removedFiles: number;
  freedBytes: number;
}

export interface GymPhotoResolvedResult {
  ok: boolean;
  src: string | null;
  fromCache: boolean;
  sizeBytes: number;
  error?: string;
}

/**
 * Strictly validates that `raw` is an `https://` frame address of the pinned `free-exercise-db`
 * commit (`<PINNED_FREE_EXERCISE_DB_PREFIX><plain-folder>/<0..=7>.jpg`).
 */
export function safePinnedExercisePhotoUrl(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  for (let i = 0; i < trimmed.length; i += 1) {
    const code = trimmed.charCodeAt(i);
    if (code <= 0x20 || code === 0x7f) return null;
    const ch = trimmed[i];
    if (ch === '?' || ch === '#' || ch === '\\' || ch === '%') return null;
  }
  if (!trimmed.startsWith(PINNED_FREE_EXERCISE_DB_PREFIX)) return null;
  const rest = trimmed.slice(PINNED_FREE_EXERCISE_DB_PREFIX.length);
  const slash = rest.indexOf('/');
  if (slash <= 0 || rest.indexOf('/', slash + 1) !== -1) return null;
  const folder = rest.slice(0, slash);
  const file = rest.slice(slash + 1);
  if (folder === '.' || folder === '..' || !GYM_PHOTO_FOLDER_RE.test(folder)) return null;
  if (!GYM_PHOTO_FRAME_RE.test(file)) return null;
  return trimmed;
}

function bytesContainSequence(data: Uint8Array, start: number, needle: number[]): boolean {
  const end = data.length - needle.length;
  for (let i = Math.max(0, start); i <= end; i += 1) {
    let matched = true;
    for (let j = 0; j < needle.length; j += 1) {
      if (data[i + j] !== needle[j]) {
        matched = false;
        break;
      }
    }
    if (matched) return true;
  }
  return false;
}

/** Validates raster image magic bytes and basic structural integrity (rejects HTML/SVG/corrupt). */
export function sniffGymPhotoMime(data: Uint8Array): string | null {
  if (data.byteLength < GYM_PHOTO_MIN_BYTES || data.byteLength > GYM_PHOTO_MAX_BYTES) {
    return null;
  }
  // JPEG: SOI (FF D8 FF) + EOI (FF D9)
  if (data[0] === 0xff && data[1] === 0xd8 && data[2] === 0xff) {
    return bytesContainSequence(data, 2, [0xff, 0xd9]) ? 'image/jpeg' : null;
  }
  // PNG: 8-byte signature + IHDR at offset 12 + IEND chunk
  if (
    data.byteLength >= 33 &&
    data[0] === 0x89 &&
    data[1] === 0x50 &&
    data[2] === 0x4e &&
    data[3] === 0x47 &&
    data[4] === 0x0d &&
    data[5] === 0x0a &&
    data[6] === 0x1a &&
    data[7] === 0x0a &&
    data[12] === 0x49 &&
    data[13] === 0x48 &&
    data[14] === 0x44 &&
    data[15] === 0x52 &&
    bytesContainSequence(data, 16, [0x49, 0x45, 0x4e, 0x44])
  ) {
    return 'image/png';
  }
  // WebP: RIFF <len> WEBP
  if (
    data.byteLength >= 16 &&
    data[0] === 0x52 &&
    data[1] === 0x49 &&
    data[2] === 0x46 &&
    data[3] === 0x46 &&
    data[8] === 0x57 &&
    data[9] === 0x45 &&
    data[10] === 0x42 &&
    data[11] === 0x50
  ) {
    const riffLen = (data[4]! | (data[5]! << 8) | (data[6]! << 16) | (data[7]! << 24)) >>> 0;
    return riffLen >= 12 && riffLen + 8 <= data.byteLength ? 'image/webp' : null;
  }
  // GIF87a / GIF89a + trailer 0x3B
  if (
    data[0] === 0x47 &&
    data[1] === 0x49 &&
    data[2] === 0x46 &&
    data[3] === 0x38 &&
    (data[4] === 0x37 || data[4] === 0x39) &&
    data[5] === 0x61
  ) {
    return bytesContainSequence(data, 6, [0x3b]) ? 'image/gif' : null;
  }
  // AVIF: ISO BMFF `ftyp` box containing `avif` or `avis`
  if (data[4] === 0x66 && data[5] === 0x74 && data[6] === 0x79 && data[7] === 0x70) {
    const boxSize = ((data[0]! << 24) | (data[1]! << 16) | (data[2]! << 8) | data[3]!) >>> 0;
    const end = Math.min(data.byteLength, Math.max(16, boxSize));
    for (let at = 8; at + 4 <= end; at += at === 8 ? 8 : 4) {
      if (
        data[at] === 0x61 &&
        data[at + 1] === 0x76 &&
        data[at + 2] === 0x69 &&
        (data[at + 3] === 0x66 || data[at + 3] === 0x73)
      ) {
        return 'image/avif';
      }
    }
  }
  return null;
}

export function hasBrowserGymPhotoCache(): boolean {
  return (
    typeof globalThis.caches !== 'undefined' &&
    globalThis.caches !== null &&
    typeof globalThis.caches.open === 'function'
  );
}

export function isGymPhotoCacheAvailable(): boolean {
  return isTauriRuntime() || hasBrowserGymPhotoCache();
}

const gymPhotoInFlight = new Map<string, Promise<GymPhotoResolvedResult>>();
const gymPhotoBlobUrls = new Map<string, string>();
let gymPhotoCacheEpoch = 0;

function revokeBlobUrl(url: string): void {
  if (url.startsWith('blob:') && typeof URL !== 'undefined' && typeof URL.revokeObjectURL === 'function') {
    try {
      URL.revokeObjectURL(url);
    } catch {
      // ignore in test environments
    }
  }
}

export function resetGymPhotoCacheMemory(): void {
  gymPhotoCacheEpoch += 1;
  gymPhotoInFlight.clear();
  for (const objectUrl of gymPhotoBlobUrls.values()) {
    revokeBlobUrl(objectUrl);
  }
  gymPhotoBlobUrls.clear();
}

export function evictGymPhotoMemoryUrl(pinnedUrl: string): void {
  const existing = gymPhotoBlobUrls.get(pinnedUrl);
  if (existing) {
    revokeBlobUrl(existing);
    gymPhotoBlobUrls.delete(pinnedUrl);
  }
}

function makeBrowserPhotoObjectUrl(pinnedUrl: string, bytes: Uint8Array, mime: string): string {
  const existing = gymPhotoBlobUrls.get(pinnedUrl);
  if (existing) return existing;
  let objectUrl: string;
  if (typeof URL !== 'undefined' && typeof URL.createObjectURL === 'function') {
    const copy = new Uint8Array(bytes.byteLength);
    copy.set(bytes);
    objectUrl = URL.createObjectURL(new Blob([copy], { type: mime }));
  } else {
    let binary = '';
    for (let i = 0; i < bytes.byteLength; i += 1) {
      binary += String.fromCharCode(bytes[i]!);
    }
    objectUrl = `data:${mime};base64,${btoa(binary)}`;
  }
  gymPhotoBlobUrls.set(pinnedUrl, objectUrl);
  return objectUrl;
}

async function pruneBrowserGymPhotoCache(
  cache: Cache,
  maxBytes: number,
  protectedUrl?: string,
): Promise<void> {
  const keys = await cache.keys();
  const entries: Array<{ url: string; size: number; used: number }> = [];
  let totalBytes = 0;
  for (const req of keys) {
    const res = await cache.match(req);
    if (!res) continue;
    const sizeHeader = Number(res.headers.get('X-Brulion-Size'));
    const size =
      Number.isFinite(sizeHeader) && sizeHeader > 0
        ? sizeHeader
        : (await res.clone().arrayBuffer()).byteLength;
    const usedHeader = Number(res.headers.get('X-Brulion-Used'));
    const used = Number.isFinite(usedHeader) ? usedHeader : 0;
    totalBytes += size;
    entries.push({ url: req.url, size, used });
  }
  if (totalBytes <= maxBytes) return;
  entries.sort((a, b) => a.used - b.used || a.url.localeCompare(b.url));
  for (const entry of entries) {
    if (totalBytes <= maxBytes) break;
    if (protectedUrl && entry.url === protectedUrl) continue;
    if (await cache.delete(entry.url)) {
      evictGymPhotoMemoryUrl(entry.url);
      totalBytes = Math.max(0, totalBytes - entry.size);
    }
  }
}

export async function gymPhotoCacheResolve(
  url: string,
  allowNetwork = true,
  maxCacheBytes = GYM_PHOTO_CACHE_MAX_BYTES,
): Promise<GymPhotoResolvedResult> {
  const pinned = safePinnedExercisePhotoUrl(url);
  if (!pinned) {
    return {
      ok: false,
      src: null,
      fromCache: false,
      sizeBytes: 0,
      error: 'EINVAL: only pinned free-exercise-db https:// URLs are allowed',
    };
  }

  if (isTauriRuntime()) {
    const epoch = gymPhotoCacheEpoch;
    const flightKey = `${epoch}:tauri:${pinned}:${allowNetwork ? '1' : '0'}`;
    const existing = gymPhotoInFlight.get(flightKey);
    if (existing) return existing;
    const task = (async (): Promise<GymPhotoResolvedResult> => {
      try {
        const res = await invoke<Partial<GymPhotoCacheResolveDto>>('gym_photo_cache_resolve', {
          url: pinned,
          allowNetwork,
        });
        if (res?.cached && typeof res.filePath === 'string' && res.filePath.length > 0) {
          return {
            ok: true,
            src: convertFileSrc(res.filePath),
            fromCache: Boolean(res.fromCache),
            sizeBytes: typeof res.sizeBytes === 'number' ? res.sizeBytes : 0,
          };
        }
        return {
          ok: false,
          src: null,
          fromCache: false,
          sizeBytes: 0,
          error: typeof res?.error === 'string' ? res.error : undefined,
        };
      } catch (err) {
        return {
          ok: false,
          src: null,
          fromCache: false,
          sizeBytes: 0,
          error: err instanceof Error ? err.message : String(err ?? ''),
        };
      } finally {
        gymPhotoInFlight.delete(flightKey);
      }
    })();
    gymPhotoInFlight.set(flightKey, task);
    return task;
  }

  if (hasBrowserGymPhotoCache()) {
    const epoch = gymPhotoCacheEpoch;
    const flightKey = `${epoch}:web:${pinned}:${allowNetwork ? '1' : '0'}`;
    const existing = gymPhotoInFlight.get(flightKey);
    if (existing) return existing;
    const task = (async (): Promise<GymPhotoResolvedResult> => {
      try {
        const cache = await globalThis.caches.open(GYM_PHOTO_CACHE_NAME);
        const hit = await cache.match(pinned);
        if (hit) {
          const buf = await hit.arrayBuffer();
          const bytes = new Uint8Array(buf);
          const mime = sniffGymPhotoMime(bytes);
          if (!mime) {
            await cache.delete(pinned);
            evictGymPhotoMemoryUrl(pinned);
          } else {
            const now = Date.now();
            const prevUsed = Number(hit.headers.get('X-Brulion-Used'));
            if (!Number.isFinite(prevUsed) || now - prevUsed >= GYM_PHOTO_TOUCH_INTERVAL_MS) {
              try {
                await cache.put(
                  pinned,
                  new Response(bytes, {
                    status: 200,
                    headers: {
                      'Content-Type': mime,
                      'X-Brulion-Size': String(bytes.byteLength),
                      'X-Brulion-Used': String(now),
                    },
                  }),
                );
              } catch {
                // Quota or read-only touch errors never block serving the valid cached image.
              }
            }
            if (epoch !== gymPhotoCacheEpoch) {
              return { ok: false, src: null, fromCache: false, sizeBytes: 0 };
            }
            return {
              ok: true,
              src: makeBrowserPhotoObjectUrl(pinned, bytes, mime),
              fromCache: true,
              sizeBytes: bytes.byteLength,
            };
          }
        }

        if (!allowNetwork || typeof globalThis.fetch !== 'function') {
          return { ok: false, src: null, fromCache: false, sizeBytes: 0 };
        }

        const resp = await globalThis.fetch(pinned, {
          mode: 'cors',
          credentials: 'omit',
          referrerPolicy: 'no-referrer',
          redirect: 'error',
        });
        if (!resp.ok) {
          return {
            ok: false,
            src: null,
            fromCache: false,
            sizeBytes: 0,
            error: `HTTP ${resp.status}`,
          };
        }
        const announced = Number(resp.headers.get('content-length'));
        if (Number.isFinite(announced) && announced > GYM_PHOTO_MAX_BYTES) {
          return {
            ok: false,
            src: null,
            fromCache: false,
            sizeBytes: 0,
            error: 'EINVAL: photo exceeds size limit',
          };
        }
        const buf = await resp.arrayBuffer();
        const bytes = new Uint8Array(buf);
        const mime = sniffGymPhotoMime(bytes);
        if (!mime || bytes.byteLength > maxCacheBytes) {
          return {
            ok: false,
            src: null,
            fromCache: false,
            sizeBytes: 0,
            error: 'EINVAL: invalid or oversized exercise photo',
          };
        }
        if (epoch !== gymPhotoCacheEpoch) {
          return { ok: false, src: null, fromCache: false, sizeBytes: 0 };
        }
        try {
          await cache.put(
            pinned,
            new Response(bytes, {
              status: 200,
              headers: {
                'Content-Type': mime,
                'X-Brulion-Size': String(bytes.byteLength),
                'X-Brulion-Used': String(Date.now()),
              },
            }),
          );
          await pruneBrowserGymPhotoCache(cache, maxCacheBytes, pinned);
        } catch {
          // Storage quota failure still lets the verified image display for this session.
        }
        return {
          ok: true,
          src: makeBrowserPhotoObjectUrl(pinned, bytes, mime),
          fromCache: false,
          sizeBytes: bytes.byteLength,
        };
      } catch (err) {
        return {
          ok: false,
          src: null,
          fromCache: false,
          sizeBytes: 0,
          error: err instanceof Error ? err.message : String(err ?? ''),
        };
      } finally {
        gymPhotoInFlight.delete(flightKey);
      }
    })();
    gymPhotoInFlight.set(flightKey, task);
    return task;
  }

  return {
    ok: true,
    src: pinned,
    fromCache: false,
    sizeBytes: 0,
  };
}

export async function gymPhotoCacheStatus(): Promise<GymPhotoCacheStatusDto> {
  if (isTauriRuntime()) {
    try {
      const res = await invoke<Partial<GymPhotoCacheStatusDto>>('gym_photo_cache_status');
      return {
        count: typeof res?.count === 'number' ? res.count : 0,
        totalBytes: typeof res?.totalBytes === 'number' ? res.totalBytes : 0,
        maxBytes: typeof res?.maxBytes === 'number' ? res.maxBytes : GYM_PHOTO_CACHE_MAX_BYTES,
        cacheDir: typeof res?.cacheDir === 'string' ? res.cacheDir : '',
      };
    } catch {
      return { count: 0, totalBytes: 0, maxBytes: GYM_PHOTO_CACHE_MAX_BYTES, cacheDir: '' };
    }
  }
  if (hasBrowserGymPhotoCache()) {
    try {
      if (typeof globalThis.caches.has === 'function') {
        const exists = await globalThis.caches.has(GYM_PHOTO_CACHE_NAME);
        if (!exists) {
          return {
            count: 0,
            totalBytes: 0,
            maxBytes: GYM_PHOTO_CACHE_MAX_BYTES,
            cacheDir: GYM_PHOTO_CACHE_NAME,
          };
        }
      }
      const cache = await globalThis.caches.open(GYM_PHOTO_CACHE_NAME);
      const keys = await cache.keys();
      let count = 0;
      let totalBytes = 0;
      for (const req of keys) {
        if (!safePinnedExercisePhotoUrl(req.url)) continue;
        const res = await cache.match(req);
        if (!res) continue;
        const sizeHeader = Number(res.headers.get('X-Brulion-Size'));
        const size =
          Number.isFinite(sizeHeader) && sizeHeader > 0
            ? sizeHeader
            : (await res.clone().arrayBuffer()).byteLength;
        if (size < GYM_PHOTO_MIN_BYTES || size > GYM_PHOTO_MAX_BYTES) continue;
        count += 1;
        totalBytes += size;
      }
      return {
        count,
        totalBytes,
        maxBytes: GYM_PHOTO_CACHE_MAX_BYTES,
        cacheDir: GYM_PHOTO_CACHE_NAME,
      };
    } catch {
      return {
        count: 0,
        totalBytes: 0,
        maxBytes: GYM_PHOTO_CACHE_MAX_BYTES,
        cacheDir: GYM_PHOTO_CACHE_NAME,
      };
    }
  }
  return { count: 0, totalBytes: 0, maxBytes: GYM_PHOTO_CACHE_MAX_BYTES, cacheDir: '' };
}

export async function gymPhotoCacheClear(): Promise<GymPhotoCacheClearDto> {
  resetGymPhotoCacheMemory();
  if (isTauriRuntime()) {
    const res = await invoke<Partial<GymPhotoCacheClearDto>>('gym_photo_cache_clear');
    return {
      removedFiles: typeof res?.removedFiles === 'number' ? res.removedFiles : 0,
      freedBytes: typeof res?.freedBytes === 'number' ? res.freedBytes : 0,
    };
  }
  if (hasBrowserGymPhotoCache()) {
    try {
      const before = await gymPhotoCacheStatus();
      await globalThis.caches.delete(GYM_PHOTO_CACHE_NAME);
      return { removedFiles: before.count, freedBytes: before.totalBytes };
    } catch {
      return { removedFiles: 0, freedBytes: 0 };
    }
  }
  return { removedFiles: 0, freedBytes: 0 };
}

export interface VaultImageCopyResult {
  ok: boolean;
  status: string;
  path: string;
  needsFallbackPng: boolean;
  error?: string;
}

export interface VaultImageShareResult {
  ok: boolean;
  status: string;
  path: string;
  error?: string;
}

export interface VaultImageSaveResult {
  ok: boolean;
  cancelled: boolean;
  savedPath?: string;
  error?: string;
}

/**
 * Copies a notebook image to the OS clipboard via the vault-jailed Rust command
 * (`vault_copy_image` in `src-tauri/src/image_actions.rs`).
 */
export async function vaultCopyImage(
  relPath: string,
  fallbackPngBase64?: string,
): Promise<VaultImageCopyResult> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      status: 'unsupported',
      path: relPath,
      needsFallbackPng: false,
      error: 'Native runtime unavailable',
    };
  }
  return invoke<VaultImageCopyResult>('vault_copy_image', {
    relPath,
    ...(fallbackPngBase64 ? { fallbackPngBase64 } : {}),
  });
}

/**
 * Opens Android's native `ACTION_SEND` Sharesheet for a notebook image via `vault_share_image`.
 */
export async function vaultShareImage(
  relPath: string,
  options?: { title?: string; chooserTitle?: string },
): Promise<VaultImageShareResult> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      status: 'unsupported',
      path: relPath,
      error: 'Native runtime unavailable',
    };
  }
  return invoke<VaultImageShareResult>('vault_share_image', {
    relPath,
    ...(options?.title ? { title: options.title } : {}),
    ...(options?.chooserTitle ? { chooserTitle: options.chooserTitle } : {}),
  });
}

/**
 * Opens a desktop Save As dialog and writes a lossless byte-for-byte copy of a notebook image
 * via `vault_save_image_copy`.
 */
export async function vaultSaveImageCopy(
  relPath: string,
  options?: { dialogTitle?: string },
): Promise<VaultImageSaveResult> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      cancelled: false,
      error: 'Native runtime unavailable',
    };
  }
  return invoke<VaultImageSaveResult>('vault_save_image_copy', {
    relPath,
    ...(options?.dialogTitle ? { dialogTitle: options.dialogTitle } : {}),
  });
}

/**
 * Reveals a notebook image in the desktop OS file manager via `vault_reveal_image`.
 */
export async function vaultRevealImage(relPath: string): Promise<boolean> {
  if (!isTauriRuntime()) {
    return false;
  }
  return Boolean(await invoke<boolean>('vault_reveal_image', { relPath }));
}

