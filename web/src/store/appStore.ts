import { invoke } from '@tauri-apps/api/core';
import { create } from 'zustand';
import type { ToastItem } from '@/components';
import { loadLanguage, normalizePolishCountdown, translate, translatePlural } from '@/i18n';
import { caldavSyncResultText } from '@/i18n/caldavSyncText';
import { createNewPage as createNewPageRpc } from '@/rpc/createNewPage';
import { createAnswerOrder, createLatestWins, type LatestTicket } from '@/utils/latestWins';
import { forgetCaptureDrafts, releaseCaptureDrafts } from '@/shell/captureDraft';
import { clearExtMacroCache } from '@/shell/extMacroCache';
import {
  assertFlowHarnessActive,
  getFixedDateMirror,
  installFlowHarnessHandle,
  isFlowHarnessActive,
  isFlowMotionSuppressed,
  configureScriptedAcpForFlowHarness,
  parseAndValidateFlowSnapshot,
  resetScriptedAcpForFlowHarness,
  setFlowFixedClock,
  setFlowHarnessActive,
  setFlowMotionSuppressed,
  teardownFlowHarnessRuntime,
  validateFixedClockInputs,
  type FlowHarnessBootConfig,
  type FlowHarnessHandle,
  type FlowResetOptions,
  type FlowResetResult,
} from '@/shell/flowHarness';
import { getJsErrorSnapshot, resetJsErrorLog } from '@/shell/jsErrorLog';
import { getQaCoverageSnapshot, resetQaCoverage } from '@/shell/qaCoverage';
import { localTodayIso } from '@/shell/localDay';
import { findVaultAttachment } from '@/shell/assetUrls';
import { sentIsSaved } from '@/shell/androidRetire';
import { canvasRefusal } from '@/shell/canvasErrors';
import { boardsFollowStore, retryRefusedBoards } from '@/shell/canvasSaves';
import { boardNameOf } from '@/shell/draftNames';
import { isSameBoard } from '@/views/canvasHistory';
import {
  draftSavesOnTheirWay,
  flushActiveEdits,
  holdsNotSavedText,
  saveOpenFields,
  sendsOnTheirWay,
  settleWithin,
  unsavedTexts,
} from '@/shell/draftFlush';
import {
  allocateDrawingDraftId,
  canvasDraftKey,
  clearAllSessionDrafts,
  draftsToAskAbout,
  findDrawingDraftFor,
  getCanvasDraft,
  forgetNotebookSessionDrafts,
  forgetThreadPrompts,
  giveBackPrompt,
  movePromptDraft,
  renameThreadPrompts,
  forgetPageDrafts,
  forgetSecretSessionDrafts,
  hideSecretSessionDrafts,
  keepDraftsAgain,
  letGoOfDrafts,
  showSecretSessionDrafts,
  getDrawingDraft,
  getPromptDraft,
  updatePromptDraft,
  writtenPaneChat,
  renameDrawingDraftTarget,
  renamePageDrafts,
  unsavedDrafts,
  writtenThreadIds,
  type UnsavedDraft,
} from '@/shell/sessionDrafts';
import { encryptedTextOnScreen } from '@/shell/encryptedTextOnScreen';
import {
  askAboutTexts,
  dropSources,
  leaveSources,
  useUnsavedSources,
  type SourceEditor,
} from '@/shell/sourceSaves';
import { slugifyHeading } from '@/shell/OfmBlocks';
import { holdQuitFor, isThreadGone } from '@/shell/useTypedDrafts';
import {
  canonicalExtensionId,
  isDestinationEnabled,
  isExtensionEnabled,
  isExtensionRunnable,
  luauExtensionsKey,
} from '@/shell/destinations';
import { resolveExtensionPaletteId } from '@/shell/extensionShortcuts';
import { NON_NOTE_FILE_RE, resolvePageByWikilink, wikiLinkPagePart } from '@/shell/fuzzy';
import {
  acpSessionCancel,
  acpThreadDelegate,
  acpMessageDelivery,
  acpThreadSend,
  acpThreadSession,
  acpThreadSetNotesAccess,
  aiApplyProposedChange,
  aiCancelStream,
  aiSendMessageStream,
  aiWritingRun,
  androidReminderSettingsFrom,
  appCheckUpdate,
  appDismissUpdate,
  BrulionClient,
  buildAndroidRemindersFromCalendar,
  caldavCreateEvent,
  caldavDeleteEvent,
  caldavGetConfig,
  caldavListEvents,
  caldavRsvpEvent,
  caldavSyncNow,
  caldavUpdateEvent,
  cancelActiveWasmPersistenceSaves,
  DEFAULT_AI_CONFIG,
  DEFAULT_CALDAV_CONFIG,
  DEFAULT_DESKTOP_SETTINGS,
  DEFAULT_KEYCHAIN_STATUS,
  DEFAULT_WEBHOOK_LIST,
  desktopGetSettings,
  desktopSaveSettings,
  diagLogEvent,
  extVmAnswerQuestion,
  extVmEvalMacro,
  extVmList,
  extVmRunCommand,
  fetchAndroidCaldavAlarms,
  getActiveVaultAssetUrls,
  getAiConfig,
  getGlobalWasmBridge,
  getSyncConfig,
  initWebRuntime,
  ioListCapabilities,
  ipcGetStatus,
  ipcReportUiState,
  ipcSetEnabled,
  type IpcLiveUiStatePayload,
  isAcpTransportAvailable,
  isAndroidTauri,
  isDesktopTauri,
  isTauriRuntime,
  isWasmRuntime,
  mergeAndroidReminders,
  normalizeRpcError,
  RpcCallError,
  rpcConflictOf,
  runNativeSync,
  scheduleAndroidReminders,
  scheduleList,
  setWasmFixedClock,
  setWasmPersistenceHarnessBypass,
  subscribeAcpEvents,
  subscribeAiStream,
  subscribeAndroidActivation,
  subscribeQuitRequested,
  syncCancel,
  syncClearHistory,
  syncGetHistory,
  syncGetPendingDeletions,
  syncKeychainStatus,
  syncResolveDeletionGuard,
  takeAndroidActivation,
  webhookList,
  type AccentName,
  type AcpDeliveryDto,
  type AcpEventDto,
  type AcpThreadDelegateArgs,
  type AcpThreadNotesAccessDto,
  type AcpThreadSendResultDto,
  type AcpToolCallDto,
  type AgentDrawingPreview,
  type AgentMode,
  type AgentProposedChange,
  type AgentQuestionCard,
  type AgentsRecordTurnParams,
  type AgentThread,
  type AiChatMessageInput,
  type AiConfigDto,
  type AiStreamFinalResultDto,
  type AiWritingArgs,
  type AiWritingResultDto,
  type AndroidActivation,
  type AndroidReminderInput,
  type ExtCommandResultDto,
  type ExtSuspendedQuestionDto,
  type SpeechSegmentDto,
  type UserMacroEntry,
  type MacrosSaveParams,
  type MacrosExpandResult,
  type ExtensionAppOverlayDto,
  type ExtensionContributionDto,
  type ExtensionQuestionDto,
  type ExtensionSharedDto,
  type AppearanceParams,
  type AppSettingsSnapshot,
  type AppUpdateStatusDto,
  type AttachmentFilterKind,
  type AttachmentItem,
  type AttachmentsListResult,
  type BacklinkItem,
  type BackupsDeleteResult,
  type BackupsListResult,
  type BackupsRestoreFromFileParams,
  type BackupsRestoreResult,
  type BackupsRunScheduledResult,
  type BackupsSaveConfigParams,
  type KeychainStatusDto,
  type SyncDeletionItemDto,
  type SyncHistoryRunDto,
  type SyncProgressDto,
  type CalDavCalendarSummaryDto,
  type CalDavConfigDto,
  type CalDavCreateEventPayload,
  type CalDavDeleteEventPayload,
  type CalDavEventMutationResult,
  type CalDavRsvpEventPayload,
  type CalDavSyncResult,
  type CalDavUpdateEventPayload,
  type CalendarItem,
  type CalendarViewMode,
  type CanvasDocument,
  type CleanupScanResult,
  type CodeProjectSummary,
  type CommandEntry,
  type CommentListResult,
  type CommentsAddParams,
  type ConflictEntry,
  type ConflictResolutionChoice,
  type DatesParseResult,
  type DesktopSettingsDto,
  type DesktopSettingsPatch,
  type DestinationKind,
  type DrawingImportExcalidrawResult,
  type DrawingSaveParams,
  type DrawingSaveResult,
  type DrawingSceneDto,
  type DrawingSummaryDto,
  type EditorBlockRefDto,
  type EditorCommand,
  type EditorHeadingRefDto,
  type EditorInputRuleResult,
  type EditorPasteHtmlResult,
  type EditorStateResult,
  type EncryptionDecryptInlineResult,
  type EncryptionEncryptInlineResult,
  type EncryptionNoteTransformResult,
  type EncryptionStatusResult,
  type EncryptionUnlockNoteResult,
  type ExtensionSummary,
  type ExternalCalendarEventDto,
  type SpellCheckBatchResult,
  type SpellCheckResult,
  type SpellConfigResult,
  type SpellDictionaryStatusDto,
  type SpellSetConfigParams,
  type WritingPresetDto,
  type FlashcardDeckSummary,
  type FlashcardItem,
  type FlashcardRating,
  type FlashcardsFitParams,
  type FlashcardsFitResult,
  type FlashcardsSaveSettingsParams,
  type FlashcardsSettingsDto,
  type FlashcardsStatsResult,
  type FolderCreateResult,
  type FolderDeleteResult,
  type FolderRelocateResult,
  type GraphDataResult,
  type GymLogSetParams,
  type GymLogWeightParams,
  type GymMutationResult,
  type GymStartPlanParams,
  type GymSummaryResult,
  type GymToggleExerciseParams,
  type GymUnit,
  type HabitEntry,
  type HabitsCreateParams,
  type HabitsLogParams,
  type HabitsUpdateParams,
  type HistoryEntryDto,
  type HistoryReadResult,
  type IoCapabilitiesDto,
  type IoExportPlanResult,
  type IoFormatsResult,
  type IpcStatusDto,
  type JournalDay,
  type JournalDayContextResult,
  type LinkedDevice,
  type LockActivityEvent,
  type LockConfigureParams,
  type LockStatus,
  type LockUnlockResult,
  type NavigateTarget,
  type NotificationItem,
  type OutlineHeading,
  type OutlineStyle,
  type PageBacklinksResult,
  type PageDetail,
  type PageMetaEntry,
  type PageQrResult,
  type PageRichBlocksResult,
  type PagePropertiesResult,
  type PageStatsDto,
  type PagesBulkActionParams,
  type PagesBulkActionResult,
  type PeriodicKind,
  type PeriodicListResult,
  type PlatformKind,
  type QuickCaptureResult,
  type RecentVault,
  type ReplaceApplyResult,
  type ReplaceUndoResult,
  type ReplacePreviewResult,
  type RpcParams,
  type RpcResult,
  type SavedSearchDto,
  type SavedTaskQuery,
  type ScheduleListDto,
  type ScheduleRuleDto,
  type SearchQueryResult,
  type SearchResult,
  type SearchSaveParams,
  type ShellEvent,
  type SyncStatus,
  type TabItem,
  type TableExportCsvResult,
  type TableMutateResult,
  type TableOp,
  type TagsBlocksResult,
  type TagEntry,
  type TagsRenameResult,
  type TaskCounts,
  type TaskFilter,
  type TaskItem,
  type TaskPageOption,
  type TaskSection,
  type TasksListParams,
  type TasksListResult,
  type TasksSaveQueryParams,
  type TasksTimeSummaryParams,
  type TasksTimeSummaryResult,
  type TasksUpdateParams,
  type TemplateEntryDto,
  type ThemePageDto,
  type TodaySummary,
  type TrashItemDto,
  type HotkeyBindingDto,
  type ThemeMode,
  type TreeListResult,
  type TreePageRef,
  type UiDensity,
  type UiLanguage,
  type UiLayoutPatch,
  type UiLayoutSnapshot,
  type UpcomingReminder,
  type VaultDeleteResult,
  type VaultStatsDto,
  type VimFeedParams,
  type VimFeedResult,
  type WebhookListDto,
} from '@/rpc';
import {
  extVmListTimers,
  extVmStopTimer,
  type ExtNotificationEventDto,
  type ExtRunningTimerDto,
  type ExtTimersEventDto,
} from '@/rpc/nativeBridge';
import {
  applyEditorSettingsToDom,
  applyThemeCssVars,
  applyUiZoom,
  clampUiZoom,
  readUiZoom,
  systemPrefersDark,
  UI_ZOOM_STORAGE_KEY,
} from '@/styles/theme';

/** `record` without `key` (the same object when it has none). */
function omitKey<T>(record: Record<string, T>, key: string): Record<string, T> {
  if (!(key in record)) return record;
  const next = { ...record };
  delete next[key];
  return next;
}

/**
 * Whether an `AiConfigDto` is configured enough to run AI actions (`WritingDialog`,
 * `ChatSidePane`, `runWritingAssistant`).
 *
 * - `'none'` is never configured.
 * - `'local'` runs on-device GGUF via `llama-server` without an API key or remote base URL;
 *   when no explicit `localModelId` is persisted yet, the backend resolves the catalog default
 *   model (`src-tauri/src/ai.rs::effective_model_for`).
 * - Remote providers (`'anthropic'`, `'openai'`) require either an API key or a custom `baseUrl`
 *   (e.g. a local Ollama / OpenAI-compatible server).
 */
export function isAiConfigConfigured(aiConfig: AiConfigDto | null | undefined): boolean {
  if (!aiConfig || aiConfig.provider === 'none') return false;
  if (aiConfig.provider === 'local') return true;
  return aiConfig.hasApiKey || Boolean(aiConfig.baseUrl?.trim());
}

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

export type SettingsSectionId =
  | 'appearance'
  | 'editor'
  | 'layout'
  | 'shortcuts'
  | 'language'
  | 'vault'
  | 'sync'
  | 'ai'
  | 'media'
  | 'security'
  | 'reminders'
  | 'backups'
  | 'system'
  | 'about'
  | 'integrations'
  | 'automation'
  | 'io'
  | 'publish'
  | 'extensions'
  | 'android';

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

let activeAcpThreadStreamCleanup: (() => void) | null = null;

function cleanupActiveAcpThreadStream(): void {
  const fn = activeAcpThreadStreamCleanup;
  activeAcpThreadStreamCleanup = null;
  fn?.();
}

function mapAcpToolsToStreamSteps(
  tools: AcpToolCallDto[],
  startedAtMs: number,
): ActiveAiToolStep[] {
  return tools.map((tool, idx) => {
    const norm = (tool.status || '').trim().toLowerCase();
    const status: ActiveAiToolStep['status'] =
      norm === 'completed' || norm === 'done' || norm === 'success'
        ? 'done'
        : norm === 'failed' || norm === 'error'
          ? 'failed'
          : 'running';
    return {
      id: tool.id || `acp-step-${idx + 1}`,
      toolName: tool.kind || 'tool',
      summary: tool.title || tool.kind || 'Running…',
      status,
      startedAtMs,
    };
  });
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

/** `ctx.page` of an item's command: its page's name, '' for a folder's row, else unknown. */
export function contributionPageName(
  slot: string,
  ctx: ContributionContext | undefined,
): string | undefined {
  const title = (path: string) => {
    const name = path.split('/').pop() ?? '';
    return /\.(md|markdown)$/i.test(name) ? name.replace(/\.(md|markdown)$/i, '') : '';
  };
  if (slot === 'folderMenu' && ctx?.path !== undefined) {
    return ctx.folder ? '' : title(ctx.path);
  }
  if (ctx?.pagePath !== undefined) return ctx.pagePath ? title(ctx.pagePath) : '';
  return undefined;
}

export function isLocalSyncProvider(provider: string | undefined | null): boolean {
  const trimmed = (provider ?? '').trim();
  return (
    !trimmed ||
    /^(local|none|brak|lokalny|lokal|this device|to urządzenie|dieses gerät)$/i.test(trimmed)
  );
}

export function normalizeSyncStatus(
  status: SyncStatus,
  conflictCountOverride?: number,
): SyncStatus {
  const conflictCount =
    conflictCountOverride !== undefined
      ? Math.max(0, conflictCountOverride)
      : Math.max(0, status.conflictCount);
  if (conflictCount === 0 && status.state === 'conflict') {
    return {
      ...status,
      conflictCount: 0,
      state: isLocalSyncProvider(status.provider) ? 'local' : 'synced',
    };
  }
  return conflictCount === status.conflictCount ? status : { ...status, conflictCount };
}

function defaultAcpSetupMessage(language: UiLanguage, setupReason?: string): string {
  const trimmed = setupReason?.trim();
  if (trimmed) return trimmed;
  return translate(language, 'agentsAcpNoInstalledHint');
}

function defaultAcpQueuedToast(language: UiLanguage, agentName?: string): string {
  return translate(language, 'agentsQueuedToast', {
    agent: agentName?.trim() || 'ACP',
  });
}

interface StartAcpTurnStreamParams {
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

/** What is open now. (Asked for a message once that has left its field.) */
export function openConversation(): OpenConversation {
  const { vaultPath, activeThreadId, activeProjectFilter } = useAppStore.getState();
  const typed =
    activeThreadId === null
      ? ''
      : getPromptDraft({ of: 'thread', vaultPath, threadId: activeThreadId }).text;
  return { vaultPath, activeThreadId, activeProjectFilter, typed };
}

/** Whether nothing else was opened since `then`, nor anything written to the thread that was open. */
export function isStillOpen(then: OpenConversation): boolean {
  const now = openConversation();
  return (
    now.vaultPath === then.vaultPath &&
    now.activeThreadId === then.activeThreadId &&
    now.typed === then.typed &&
    now.activeProjectFilter === then.activeProjectFilter
  );
}

/**
 * Opens the thread of a message, or one just made, unless something else was opened since the message
 * was written, or the open thread was written to: the rest of that text would go elsewhere. `null`:
 * the message is of a chat beside the view, and opens nothing.
 */
function openedThread(
  atSend: OpenConversation | null,
  threadId: string,
): Partial<Pick<AppState, 'activeThreadId'>> {
  return atSend !== null && isStillOpen(atSend) ? { activeThreadId: threadId } : {};
}

/** The threads the built-in AI answers: a new one is only here until its answer is written. */
const answeredThreadIds = new Set<string>();

/** The list just read, with those of them that it does not know yet. */
function withAnsweredThreads(shown: AgentThread[], listed: AgentThread[]): AgentThread[] {
  const isListed = (id: string) => listed.some((th) => th.id === id);
  return [...shown.filter(({ id }) => answeredThreadIds.has(id) && !isListed(id)), ...listed];
}

/** The threads this window is deleting: what is written to them goes with them. */
const deletedHere = new Set<string>();

/**
 * Another window or computer deleted threads that are written to here: the text goes on in the start
 * field of Agents, for no field would show it. Told once the threads just read are in the list.
 */
function freeTextOfGoneThreads(get: () => AppState): void {
  const { vaultPath } = get();
  for (const threadId of writtenThreadIds(vaultPath)) {
    void isThreadGone(vaultPath, threadId).then((isGone) => {
      // (A new thread the built-in AI still answers is in no list yet.)
      if (!isGone || answeredThreadIds.has(threadId) || deletedHere.has(threadId)) return;
      if (get().lockStatus.locked) return;
      const start = { of: 'start', vaultPath, project: '' } as const;
      movePromptDraft({ of: 'thread', vaultPath, threadId }, start, '');
    });
  }
}

function workingThreadsCount(threads: readonly AgentThread[]): number {
  return threads.filter((th) => th.state === 'working').length;
}

/**
 * The message of a thread that waited for its turn, or was written in a dialog, goes into the
 * thread's own field when the paired computer cannot be given it, and the user hears why.
 */
function giveBackToThread(
  get: () => AppState,
  notebook: string,
  threadId: string,
  text: string,
  delivery: Promise<AcpDeliveryDto>,
): void {
  void delivery.then(async ({ givenBack, reason, order }) => {
    if (reason) {
      const id = `agents-not-sent-${threadId}`;
      get().pushToast({ id, message: reason, tone: 'danger' });
    }
    if (!givenBack) return;
    // (It is in no field until the thread was looked for: a quit waits for that.)
    const settle = holdQuitFor();
    try {
      // (Of a thread deleted meanwhile the messages went with it.)
      if (await isThreadGone(notebook, threadId)) return;
      const thread = get().agentThreads.find((th) => th.id === threadId);
      giveBackPrompt({ of: 'thread', vaultPath: notebook, threadId }, thread?.title ?? '', {
        order,
        text,
      });
    } finally {
      settle();
    }
  });
}

/** Shows the turn in its thread; nothing where another notebook was opened meanwhile. */
async function startAcpTurnStream(params: StartAcpTurnStreamParams): Promise<void> {
  const {
    get,
    set,
    acpRouted,
    trimmedMessage,
    knownMessageIds,
    notebook,
    fallbackThreadId,
    effectiveProject,
    effectiveMode,
    effectiveModel,
    explicitAgentId,
    explicitNotesAccess,
    explicitEnvMode,
    explicitTargetDeviceId,
    delivery,
    unsubAcp,
    earlyEvents,
    bindSubscription,
  } = params;

  const { client, language } = get();
  cleanupActiveAcpThreadStream();

  const acpSessionId = acpRouted.sessionId;
  const targetThreadId =
    acpRouted.threadId ||
    fallbackThreadId ||
    `acp-thread-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`;
  const resolvedAgentName =
    acpRouted.agentName || effectiveModel || acpRouted.agentId || explicitAgentId || 'ACP';
  const resolvedAgentId = acpRouted.agentId ?? explicitAgentId;
  const resolvedNotesAccess = acpRouted.notesAccess ?? explicitNotesAccess;
  const resolvedEnvMode = acpRouted.envMode ?? explicitEnvMode;
  const now = new Date();
  const timestamp = `${pad2(now.getHours())}:${pad2(now.getMinutes())}`;
  const streamId = `acp-stream-${acpSessionId}-${Date.now()}`;
  const replyMessageId = `acp-assistant-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
  const startedAtMs = Date.now();

  const listTicket = agentsListOrder.begin();
  const listRead = client ? await client.call('agents.list', {}).catch(() => null) : null;
  if (get().vaultPath !== notebook) {
    // (Another one was opened meanwhile: the shell keeps the thread of its own.)
    unsubAcp();
    return;
  }
  const listAfterSend = listRead && listTicket.take() ? listRead : null;
  const baseThreads = listAfterSend ? listAfterSend.threads : get().agentThreads;
  const existingIdx = baseThreads.findIndex((th) => th.id === targetThreadId);
  let nextThreads: AgentThread[];
  let baseMessageCount = 0;

  if (existingIdx >= 0) {
    const current = baseThreads[existingIdx]!;
    // The message is recorded before the send returns; a quick agent's answer may stand after it
    // already.
    const promptIdx = current.messages.findLastIndex(
      (msg) =>
        msg.role === 'user' && msg.text.trim() === trimmedMessage && !knownMessageIds.has(msg.id),
    );
    const nextMessages =
      promptIdx >= 0
        ? current.messages
        : [
            ...current.messages,
            {
              id: `acp-user-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
              role: 'user' as const,
              text: trimmedMessage,
              timestamp,
            },
          ];
    baseMessageCount = promptIdx >= 0 ? promptIdx + 1 : nextMessages.length;
    const mergedNotesAccess = resolvedNotesAccess ?? current.notesAccess;
    const mergedAgentId = resolvedAgentId ?? current.acpAgentId;
    const mergedAcpSessionId = acpRouted.acpSessionId ?? current.acpSessionId;
    const mergedWorktreePath = acpRouted.worktreePath ?? current.worktreePath;
    const mergedBranch = acpRouted.branch ?? current.branch;
    const mergedEnvMode = resolvedEnvMode ?? current.envMode;
    const mergedTargetDeviceId = explicitTargetDeviceId ?? current.targetDeviceId;
    const updated: AgentThread = {
      ...current,
      model: resolvedAgentName,
      updatedAgo: timestamp,
      unread: false,
      messages: nextMessages,
      ...(typeof mergedNotesAccess === 'boolean' ? { notesAccess: mergedNotesAccess } : {}),
      ...(mergedAgentId ? { acpAgentId: mergedAgentId } : {}),
      ...(mergedAcpSessionId ? { acpSessionId: mergedAcpSessionId } : {}),
      ...(mergedWorktreePath ? { worktreePath: mergedWorktreePath } : {}),
      ...(mergedBranch ? { branch: mergedBranch } : {}),
      ...(mergedEnvMode ? { envMode: mergedEnvMode } : {}),
      ...(mergedTargetDeviceId ? { targetDeviceId: mergedTargetDeviceId } : {}),
    };
    nextThreads = baseThreads.map((th, idx) => (idx === existingIdx ? updated : th));
  } else {
    const created: AgentThread = {
      id: targetThreadId,
      title:
        trimmedMessage.length > 48
          ? `${trimmedMessage.slice(0, 48).trimEnd()}…`
          : trimmedMessage,
      project: effectiveProject ?? translate(language, 'agentsUnifiedSectionNotes'),
      model: resolvedAgentName,
      mode: effectiveMode ?? 'build',
      state: 'idle',
      updatedAgo: timestamp,
      updatedAtMs: startedAtMs,
      unread: false,
      changedFilesCount: 0,
      ...(typeof resolvedNotesAccess === 'boolean' ? { notesAccess: resolvedNotesAccess } : {}),
      ...(resolvedAgentId ? { acpAgentId: resolvedAgentId } : {}),
      ...(acpRouted.acpSessionId ? { acpSessionId: acpRouted.acpSessionId } : {}),
      ...(acpRouted.worktreePath ? { worktreePath: acpRouted.worktreePath } : {}),
      ...(acpRouted.branch ? { branch: acpRouted.branch } : {}),
      ...(resolvedEnvMode ? { envMode: resolvedEnvMode } : {}),
      ...(explicitTargetDeviceId ? { targetDeviceId: explicitTargetDeviceId } : {}),
      messages: [
        {
          id: `acp-user-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
          role: 'user',
          text: trimmedMessage,
          timestamp,
        },
      ],
    };
    baseMessageCount = 1;
    nextThreads = [created, ...baseThreads];
  }

  set({
    ...openedThread(params.openedAtSend, targetThreadId),
    agentThreads: nextThreads,
    acpSetupNotice: null,
    ...(listAfterSend
      ? {
          agentDevices: listAfterSend.devices,
          waitingAgentsCount: listAfterSend.waitingCount,
        }
      : {}),
    runningAgentsCount: Math.max(
      listAfterSend?.runningCount ?? 0,
      nextThreads.filter((th) => th.state === 'working').length,
      1,
    ),
    activeAiStream: {
      streamId,
      acpSessionId,
      threadId: targetThreadId,
      messageId: replyMessageId,
      status: 'connecting',
      text: '',
      thinking: '',
      toolSteps: [],
      proposedChanges: [],
      drawings: [],
      startedAtMs,
    },
  });
  // (At once: what was typed on meanwhile is in the thread's field before that is drawn.)
  params.onThread?.(targetThreadId, !delivery);

  let settled = false;
  let sawTurnActivity = false;
  let sawLinkedPoll = false;
  let pollTimer: number | null = null;

  const teardown = () => {
    if (pollTimer !== null) {
      window.clearInterval(pollTimer);
      pollTimer = null;
    }
    unsubAcp();
    if (activeAcpThreadStreamCleanup === teardown) {
      activeAcpThreadStreamCleanup = null;
    }
  };
  activeAcpThreadStreamCleanup = teardown;

  const finalizeAcpTurn = async (outcome: {
    kind: 'done' | 'error' | 'cancelled' | 'givenBack';
    text?: string;
    error?: string;
  }) => {
    if (settled) return;
    settled = true;
    teardown();
    // (A message given back is no turn that failed: the thread does not hold it.)
    if ((await delivery)?.givenBack) outcome = { kind: 'givenBack' };

    const activeStream = get().activeAiStream;
    const streamSnapshot = activeStream?.streamId === streamId ? activeStream : null;
    await acpThreadSession({
      threadId: targetThreadId,
      ...(effectiveProject ? { project: effectiveProject } : {}),
      ...(effectiveMode ? { mode: effectiveMode } : {}),
      ...(effectiveModel ? { model: effectiveModel } : {}),
      sync: true,
    });
    const currentClient = get().client;
    const ticket = agentsListOrder.begin();
    const refreshed = currentClient
      ? await currentClient.call('agents.list', {}).catch(() => null)
      : null;
    const isNewestList = refreshed !== null && ticket.take();

    const refreshedThread = refreshed?.threads.find((th) => th.id === targetThreadId);
    const backendRecordedReply = Boolean(
      refreshedThread &&
        refreshedThread.messages.length > baseMessageCount &&
        refreshedThread.messages.at(-1)?.role === 'assistant',
    );

    const replyTime = new Date();
    const replyTimestamp = `${pad2(replyTime.getHours())}:${pad2(replyTime.getMinutes())}`;
    const finalText = outcome.text || streamSnapshot?.text || '';
    const finalThinking = streamSnapshot?.thinking || undefined;
    const errMsg = outcome.error || streamSnapshot?.error || 'ACP agent error';

    if (get().vaultPath !== notebook) {
      // Another notebook is open: nothing of this thread belongs there. The shell writes the
      // answer into its own once that is open again.
      set((state) => (state.activeAiStream?.streamId === streamId ? { activeAiStream: null } : {}));
    } else if (outcome.kind === 'givenBack') {
      set((state) => {
        const threads = refreshed
          ? isNewestList
            ? refreshed.threads
            : state.agentThreads.map((th) => (th.id === targetThreadId ? (refreshedThread ?? th) : th))
          : state.agentThreads.map((th) =>
              th.id === targetThreadId
                ? { ...th, messages: th.messages.slice(0, baseMessageCount - 1) }
                : th,
            );
        return {
          ...(state.activeAiStream?.streamId === streamId ? { activeAiStream: null } : {}),
          agentThreads: threads,
          runningAgentsCount: workingThreadsCount(threads),
        };
      });
    } else if (backendRecordedReply && refreshed && refreshedThread) {
      set((state) => ({
        ...(state.activeAiStream?.streamId === streamId ? { activeAiStream: null } : {}),
        ...(isNewestList
          ? {
              agentThreads: refreshed.threads,
              agentDevices: refreshed.devices,
              waitingAgentsCount: refreshed.waitingCount,
              runningAgentsCount: refreshed.runningCount,
            }
          : {
              agentThreads: state.agentThreads.map((th) =>
                th.id === targetThreadId && th.messages.length < refreshedThread.messages.length
                  ? refreshedThread
                  : th,
              ),
              runningAgentsCount: workingThreadsCount(state.agentThreads),
            }),
      }));
    } else if (outcome.kind === 'error') {
      const errorText = failedAiReplyText(get().language, finalText, errMsg);
      const trimmedThinking = finalThinking?.trim() ? finalThinking : undefined;
      let persistedThread: AgentThread | null = null;
      if (currentClient) {
        try {
          const backendHasUserPrompt = Boolean(
            refreshedThread &&
              refreshedThread.messages.at(-1)?.role === 'user' &&
              refreshedThread.messages.at(-1)?.text.trim() === trimmedMessage,
          );
          const persisted = await currentClient.call('agents.recordTurn', {
            threadId: targetThreadId,
            title:
              refreshedThread?.title ??
              get().agentThreads.find((th) => th.id === targetThreadId)?.title,
            project: effectiveProject ?? translate(get().language, 'agentsUnifiedSectionNotes'),
            model: resolvedAgentName,
            mode: effectiveMode ?? 'build',
            ...(typeof resolvedNotesAccess === 'boolean' ? { notesAccess: resolvedNotesAccess } : {}),
            ...(resolvedAgentId ? { acpAgentId: resolvedAgentId } : {}),
            ...(acpRouted.acpSessionId ? { acpSessionId: acpRouted.acpSessionId } : {}),
            ...(acpRouted.worktreePath ? { worktreePath: acpRouted.worktreePath } : {}),
            ...(acpRouted.branch ? { branch: acpRouted.branch } : {}),
            ...(resolvedEnvMode ? { envMode: resolvedEnvMode } : {}),
            ...(explicitTargetDeviceId ? { targetDeviceId: explicitTargetDeviceId } : {}),
            ...(backendHasUserPrompt ? {} : { userMessage: trimmedMessage }),
            assistantMessage: errorText,
            ...(trimmedThinking ? { thinking: trimmedThinking } : {}),
            workLog: resolvedAgentName,
          });
          persistedThread = { ...persisted.thread, state: 'failed' };
        } catch {
          // Keep in-memory thread if vault isn't writable
        }
      }

      set((state) => {
        if (persistedThread) {
          const mergedThread = persistedThread;
          const hasTarget = state.agentThreads.some(
            (th) => th.id === mergedThread.id || th.id === targetThreadId,
          );
          const updatedThreads = hasTarget
            ? state.agentThreads
                .map((th) =>
                  th.id === mergedThread.id || th.id === targetThreadId ? mergedThread : th,
                )
                .filter((th, idx, arr) => arr.findIndex((item) => item.id === th.id) === idx)
            : [mergedThread, ...state.agentThreads];
          return {
            ...(state.activeAiStream?.streamId === streamId ? { activeAiStream: null } : {}),
            ...(state.activeThreadId === targetThreadId
              ? { activeThreadId: mergedThread.id }
              : {}),
            agentThreads: updatedThreads,
            runningAgentsCount: updatedThreads.filter((th) => th.state === 'working').length,
          };
        }
        const errorMessage = {
          id: replyMessageId,
          role: 'assistant' as const,
          text: errorText,
          timestamp: replyTimestamp,
          ...(trimmedThinking ? { thinking: trimmedThinking } : {}),
          workLog: resolvedAgentName,
        };
        const updatedThreads = state.agentThreads.map((th) =>
          th.id === targetThreadId
            ? {
                ...th,
                state: 'failed' as const,
                updatedAgo: replyTimestamp,
                messages: [...th.messages, errorMessage],
              }
            : th,
        );
        return {
          ...(state.activeAiStream?.streamId === streamId ? { activeAiStream: null } : {}),
          agentThreads: updatedThreads,
          runningAgentsCount: updatedThreads.filter((th) => th.state === 'working').length,
        };
      });
    } else if (finalText) {
      const assistantMessage = {
        id: replyMessageId,
        role: 'assistant' as const,
        text: finalText,
        timestamp: replyTimestamp,
        ...(finalThinking ? { thinking: finalThinking } : {}),
        workLog: resolvedAgentName,
      };
      set((state) => {
        const updatedThreads = state.agentThreads.map((th) =>
          th.id === targetThreadId
            ? {
                ...th,
                model: resolvedAgentName,
                state: 'idle' as const,
                updatedAgo: replyTimestamp,
                messages: [...th.messages, assistantMessage],
              }
            : th,
        );
        return {
          ...(state.activeAiStream?.streamId === streamId ? { activeAiStream: null } : {}),
          agentThreads: updatedThreads,
          runningAgentsCount: updatedThreads.filter((th) => th.state === 'working').length,
        };
      });
    } else {
      set((state) => ({
        ...(state.activeAiStream?.streamId === streamId ? { activeAiStream: null } : {}),
        ...(refreshed && isNewestList
          ? {
              agentThreads: refreshed.threads,
              agentDevices: refreshed.devices,
              waitingAgentsCount: refreshed.waitingCount,
              runningAgentsCount: refreshed.runningCount,
            }
          : { runningAgentsCount: workingThreadsCount(state.agentThreads) }),
      }));
    }

    if (outcome.kind === 'error') {
      get().pushToast({
        id: `acp-error-${Date.now()}`,
        message: translate(get().language, 'agentsAiErrorToast', { message: errMsg }),
        tone: 'danger',
      });
    }
  };

  const handleAcpEvent = (ev: AcpEventDto) => {
    if (settled || ev.sessionId !== acpSessionId) return;
    const cur = get().activeAiStream;
    if (!cur || cur.streamId !== streamId) {
      teardown();
      return;
    }
    if (ev.kind === 'delta') {
      sawTurnActivity = true;
      set((state) => {
        const active = state.activeAiStream;
        if (!active || active.streamId !== streamId) return {};
        return {
          activeAiStream: {
            ...active,
            status: 'streaming',
            text: typeof ev.text === 'string' ? ev.text : active.text + (ev.delta ?? ''),
            thinking: typeof ev.thoughts === 'string' ? ev.thoughts : active.thinking,
          },
        };
      });
      return;
    }
    if (ev.kind === 'activity' && ev.activity) {
      sawTurnActivity = true;
      const activity = ev.activity;
      set((state) => {
        const active = state.activeAiStream;
        if (!active || active.streamId !== streamId) return {};
        return {
          activeAiStream: {
            ...active,
            status: 'tool',
            toolSteps: mapAcpToolsToStreamSteps(activity.tools, active.startedAtMs),
          },
        };
      });
      return;
    }
    if (ev.kind === 'toolApproval') {
      sawTurnActivity = true;
      set((state) => {
        const active = state.activeAiStream;
        if (!active || active.streamId !== streamId) return {};
        return {
          activeAiStream: {
            ...active,
            status: 'tool',
          },
        };
      });
      return;
    }
    if (ev.kind === 'done') {
      void finalizeAcpTurn({ kind: 'done', text: ev.text });
      return;
    }
    if (ev.kind === 'error') {
      void finalizeAcpTurn({ kind: 'error', error: ev.error });
      return;
    }
    if (ev.kind === 'status') {
      if (ev.status === 'working' || ev.status === 'waiting_approval') {
        sawTurnActivity = true;
      } else if (
        ev.status === 'stopped' ||
        (ev.status === 'ready' && (sawTurnActivity || cur.status === 'stopped'))
      ) {
        void finalizeAcpTurn({
          kind: cur.status === 'stopped' ? 'cancelled' : 'done',
        });
      }
    }
  };

  void delivery?.then(({ givenBack }) => {
    if (givenBack) void finalizeAcpTurn({ kind: 'givenBack' });
  });
  bindSubscription(acpSessionId, handleAcpEvent);
  for (const queued of earlyEvents) {
    handleAcpEvent(queued);
  }

  if (!settled) {
    pollTimer = window.setInterval(() => {
      if (settled) return;
      void acpThreadSession({
        threadId: targetThreadId,
        ...(effectiveProject ? { project: effectiveProject } : {}),
        ...(effectiveMode ? { mode: effectiveMode } : {}),
        ...(effectiveModel ? { model: effectiveModel } : {}),
        sync: false,
      }).then((info) => {
        if (settled) return;
        if (info.linked) {
          sawLinkedPoll = true;
          if (info.status === 'error') {
            void finalizeAcpTurn({ kind: 'error', error: info.error });
          } else if (info.status === 'ready' || info.status === 'stopped') {
            const active = get().activeAiStream;
            void finalizeAcpTurn({
              kind: active?.status === 'stopped' ? 'cancelled' : 'done',
            });
          }
        } else if (sawLinkedPoll) {
          void finalizeAcpTurn({ kind: 'done' });
        }
      });
    }, 1500);
  }
}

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
  extensionApprovalTarget: { extensionId: string; path?: string } | null;
  openExtensionApproval: (extensionId: string, path?: string) => void;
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

const DEFAULT_TOAST_DURATION_MS = 4500;
const ACTION_TOAST_DURATION_MS = 7000;
const TOAST_DEDUP_WINDOW_MS = 1500;
const MAX_VISIBLE_TOASTS = 3;

const toastTimers = new Map<string, ReturnType<typeof setTimeout>>();
const recentToastSignatures = new Map<string, number>();

/**
 * The last `navigate` event of the shell: how many there were, and where the last one led.
 * `runCommand` reads it to tell whether the shell's event has already taken the view where the
 * command's answer says to go.
 */
let lastNavigateEvent = { count: 0, target: '' };

function toastDedupKey(toast: Pick<ToastItem, 'message' | 'tone' | 'actionLabel'>): string {
  return `${toast.tone ?? 'neutral'}\u0000${toast.actionLabel ?? ''}\u0000${toast.message}`;
}

function clearToastTimer(id: string): void {
  const existing = toastTimers.get(id);
  if (existing !== undefined) {
    clearTimeout(existing);
    toastTimers.delete(id);
  }
}

function clearAllToastTimers(): void {
  for (const timer of toastTimers.values()) {
    clearTimeout(timer);
  }
  toastTimers.clear();
}

const DEFAULT_TASK_COUNTS: TaskCounts = {
  all: 0,
  open: 0,
  overdue: 0,
  today: 0,
  reminder: 0,
  done: 0,
};

const DEFAULT_SYNC_STATUS: SyncStatus = {
  state: 'local',
  lastSyncedAt: '—',
  conflictCount: 0,
  provider: 'Local',
};

const DEFAULT_LOCK_STATUS: LockStatus = {
  enabled: false,
  locked: false,
  encryptedVault: false,
  autoLockMinutes: 0,
  configured: false,
  pinConfigured: false,
  idleTimeoutMinutes: 0,
  lockOnBackground: false,
  retryAfterMs: 0,
  failedAttempts: 0,
  keyringCount: 0,
  encryptedNotesOpen: false,
};

function pad2(n: number): string {
  return String(n).padStart(2, '0');
}

export function currentMonthRange(now: Date = new Date()): { start: string; end: string } {
  const year = now.getFullYear();
  const month = now.getMonth();
  const lastDay = new Date(year, month + 1, 0).getDate();
  return {
    start: `${year}-${pad2(month + 1)}-01`,
    end: `${year}-${pad2(month + 1)}-${pad2(lastDay)}`,
  };
}

function currentIsoDate(now: Date = new Date()): string {
  return `${now.getFullYear()}-${pad2(now.getMonth() + 1)}-${pad2(now.getDate())}`;
}

function addIsoDays(isoDate: string, days: number): string {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(isoDate.trim());
  if (!match) {
    const d = new Date();
    d.setDate(d.getDate() + days);
    return currentIsoDate(d);
  }
  const d = new Date(Number(match[1]), Number(match[2]) - 1, Number(match[3]));
  d.setDate(d.getDate() + days);
  return currentIsoDate(d);
}

function monthRangeForIsoDate(isoDate: string): { start: string; end: string } | null {
  const match = /^(\d{4})-(\d{2})-\d{2}$/.exec(isoDate.trim());
  if (!match) return null;
  const year = Number(match[1]);
  const monthIndex = Number(match[2]) - 1;
  if (monthIndex < 0 || monthIndex > 11) return null;
  const lastDay = new Date(year, monthIndex + 1, 0).getDate();
  return {
    start: `${year}-${pad2(monthIndex + 1)}-01`,
    end: `${year}-${pad2(monthIndex + 1)}-${pad2(lastDay)}`,
  };
}

function stripPageTargetFragment(raw: string): string {
  const withoutAlias = raw.split('|')[0] ?? raw;
  return ((withoutAlias.split('#')[0] ?? '').split('^')[0] ?? '').trim();
}

const DRAWING_FILE_RE = /\.(?:svg|excalidraw|excalidraw\.md)$/i;

function normalizeExactAttachmentPath(raw: string): string {
  return raw.trim().replace(/\\/g, '/').replace(/^\.\//, '').replace(/^\/+/, '');
}

function findExactAttachmentPath(
  clean: string,
  attachments: AttachmentItem[],
): AttachmentItem | null {
  const norm = normalizeExactAttachmentPath(clean);
  if (!norm) return null;
  const lower = norm.toLowerCase();
  return (
    attachments.find((a) => {
      const p = normalizeExactAttachmentPath(a.path);
      return p === norm || p.toLowerCase() === lower;
    }) ?? null
  );
}

/**
 * Whether the board opens for a drawing that was not read, to say why: a damaged one and one the
 * disk refuses. A picture without a scene, one too large and a missing one go to the viewer. (The
 * shell's `resolve_open_ref` has the same rule.)
 */
function drawingErrorOpensBoard(code: string | undefined): boolean {
  return code === 'drawing_damaged' || code === 'io_error';
}

/**
 * The drawing of Obsidian's Excalidraw plugin that a link means: such a file is a page
 * (`Plan.excalidraw.md`), and Obsidian writes the link without the `.md` (docs/SYNTAX.md, "Embeds of
 * drawings").
 */
function drawingPageOf(target: string, state: AppState): string | undefined {
  const pages = (state.tree?.folders ?? [])
    .flatMap((folder) => folder.pages)
    .filter((page) => /\.excalidraw\.md$/i.test(page.id));
  const id = /\.md$/i.test(target) ? target : `${target}.md`;
  return (pages.find((page) => page.id === id) ?? resolvePageByWikilink(pages, target))?.id;
}

function resolveSpecialFileRoute(
  rawPath: string,
  attachments: AttachmentItem[],
): NavigateTarget | null {
  const clean = stripPageTargetFragment(rawPath);
  if (!clean) return null;
  if (/\.base$/i.test(clean)) {
    const hit = findVaultAttachment(clean, attachments);
    return { destination: 'bases', baseId: hit ? hit.path : clean };
  }
  if (/\.canvas$/i.test(clean)) {
    const hit = findVaultAttachment(clean, attachments);
    return { destination: 'canvas', canvasId: hit ? hit.path : clean };
  }
  if (/\.pdf$/i.test(clean)) {
    const hit = findVaultAttachment(clean, attachments);
    const resolved = hit ? hit.path : clean;
    const hashIdx = rawPath.indexOf('#');
    const frag = hashIdx >= 0 ? rawPath.slice(hashIdx + 1) : '';
    const pageMatch = /page=(\d+)/i.exec(frag);
    return {
      destination: 'pdf',
      filePath: pageMatch ? `${resolved}#page=${pageMatch[1]}` : resolved,
    };
  }
  if (!DRAWING_FILE_RE.test(clean)) {
    if (NON_NOTE_FILE_RE.test(clean)) {
      const hit = findVaultAttachment(clean, attachments);
      return { destination: 'attachments', filePath: hit ? hit.path : clean };
    }
    const exactHit = findExactAttachmentPath(clean, attachments);
    if (exactHit) {
      return { destination: 'attachments', filePath: exactHit.path };
    }
  }
  return null;
}

function currentTargetFromState(state: AppState): NavigateTarget {
  return {
    destination: state.activeDestination,
    pageId: state.activePageId ?? undefined,
    // The selected agent thread is remembered across views, but it is part of where the user is
    // only in Agents: elsewhere it would make every history entry differ from a plain target
    // (re-opening the open page recorded it again) and bring back an old thread on Back.
    ...(state.activeDestination === 'agents' && state.activeThreadId
      ? { threadId: state.activeThreadId }
      : {}),
    tag: state.activeTag ?? undefined,
    extensionId: state.activeExtensionId ?? undefined,
    viewId: state.activeExtensionViewId ?? undefined,
    // Held by the store and not read from the selected tab: `selectTab` and `closeTab` select
    // the new tab before they navigate, so the tab no longer says which file was left.
    filePath: state.activeFilePath ?? undefined,
    url: state.activeUrl ?? undefined,
    ...(state.activeDestination === 'bases' && state.activeBasePath
      ? { baseId: state.activeBasePath }
      : {}),
    ...(state.activeDestination === 'canvas' && state.activeCanvas?.id
      ? { canvasId: state.activeCanvas.id }
      : {}),
  };
}

/**
 * Whether `target` may be shown: a destination owned by an extension that is switched off
 * (built-in or the user's) may not.
 */
function targetIsEnabled(
  state: Pick<AppState, 'extensions' | 'extensionOverlay' | 'platform'>,
  target: NavigateTarget,
): boolean {
  if (
    target.destination === 'extension' &&
    target.extensionId &&
    !isExtensionRunnable(state.extensions, state.extensionOverlay, target.extensionId)
  ) {
    return false;
  }
  return isDestinationEnabled(target.destination, state.extensions, state.platform);
}

/**
 * Whether the view `state` shows is the one `target` stands for (a tab's target): the same
 * destination, page and extension view, and whatever else the target names of what the store
 * holds.
 */
function showsTarget(state: AppState, target: NavigateTarget): boolean {
  const shown = (wanted: string | undefined, held: string | null | undefined) =>
    !wanted || wanted === held;
  return (
    state.activeDestination === target.destination &&
    (target.pageId ?? null) === state.activePageId &&
    (target.extensionId ?? null) === state.activeExtensionId &&
    (target.viewId ?? null) === state.activeExtensionViewId &&
    (target.filePath ?? null) === state.activeFilePath &&
    (target.url ?? null) === state.activeUrl &&
    shown(target.baseId, state.activeBasePath) &&
    shown(target.canvasId, state.activeCanvas?.id) &&
    shown(target.threadId, state.activeThreadId) &&
    shown(target.tag, state.activeTag) &&
    shown(target.date, state.selectedCalendarDate)
  );
}

const navGuard = createLatestWins();
/** A split-pane open asked for later (or a close/swap/vault switch) supersedes earlier reads. */
const splitPaneGuard = createLatestWins();
/** A drawing asked for later replaces one whose `drawing.read` has not answered yet. */
const drawingOpenGuard = createLatestWins();
const calendarLoadGuard = createLatestWins();
const derivedRefreshGuard = createLatestWins();
const DERIVED_REFRESH_DEBOUNCE_MS = 180;

interface PendingDerivedRefresh {
  timer: ReturnType<typeof setTimeout>;
  client: BrulionClient;
  vaultPath: string;
  pageId: string;
  encryptionLockRevision: number;
}

let pendingDerivedRefresh: PendingDerivedRefresh | null = null;

function cancelPendingDerivedRefresh(invalidateGuard = true): void {
  if (pendingDerivedRefresh) {
    clearTimeout(pendingDerivedRefresh.timer);
    pendingDerivedRefresh = null;
  }
  if (invalidateGuard) {
    derivedRefreshGuard.invalidate();
  }
}

function areTreePageRefsEqual(a: readonly TreePageRef[], b: readonly TreePageRef[]): boolean {
  if (a === b) return true;
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i += 1) {
    const x = a[i]!;
    const y = b[i]!;
    if (
      x.id !== y.id ||
      x.title !== y.title ||
      x.folderId !== y.folderId ||
      x.folderName !== y.folderName ||
      Boolean(x.favorite) !== Boolean(y.favorite) ||
      x.openTasks !== y.openTasks ||
      x.overdueTasks !== y.overdueTasks ||
      x.updatedAt !== y.updatedAt ||
      Boolean(x.isJournal) !== Boolean(y.isJournal) ||
      Boolean(x.encrypted) !== Boolean(y.encrypted)
    ) {
      return false;
    }
  }
  return true;
}

function areTreeListsEqual(a: TreeListResult | null, b: TreeListResult | null): boolean {
  if (a === b) return true;
  if (!a || !b) return false;
  if (
    a.totalPages !== b.totalPages ||
    a.openTasks !== b.openTasks ||
    a.overdueTasks !== b.overdueTasks ||
    a.folders.length !== b.folders.length ||
    !areTreePageRefsEqual(a.favorites, b.favorites) ||
    !areTreePageRefsEqual(a.recent, b.recent)
  ) {
    return false;
  }
  for (let i = 0; i < a.folders.length; i += 1) {
    const fa = a.folders[i]!;
    const fb = b.folders[i]!;
    if (
      fa.id !== fb.id ||
      fa.name !== fb.name ||
      fa.systemKind !== fb.systemKind ||
      fa.pageCount !== fb.pageCount ||
      !areTreePageRefsEqual(fa.pages, fb.pages)
    ) {
      return false;
    }
  }
  return true;
}

function areTagListsEqual(a: readonly TagEntry[], b: readonly TagEntry[]): boolean {
  if (a === b) return true;
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i += 1) {
    const x = a[i]!;
    const y = b[i]!;
    if (
      x.name !== y.name ||
      x.count !== y.count ||
      x.parent !== y.parent ||
      x.pageIds.length !== y.pageIds.length
    ) {
      return false;
    }
    for (let j = 0; j < x.pageIds.length; j += 1) {
      if (x.pageIds[j] !== y.pageIds[j]) return false;
    }
  }
  return true;
}

async function executeDerivedRefresh(
  client: BrulionClient,
  expectedVaultPath: string,
  targetPageId: string,
  startEncryptionLockRevision: number,
  includePageScoped: boolean,
  get: () => AppState,
  set: StoreSetter,
): Promise<void> {
  const derivedTicket = derivedRefreshGuard.begin();
  const isStale = () =>
    !derivedTicket.isCurrent() ||
    get().client !== client ||
    get().vaultPath !== expectedVaultPath ||
    get().lockStatus.locked ||
    get().encryptionLockRevision !== startEncryptionLockRevision;

  if (isStale()) return;

  const {
    taskFilter,
    taskListParams,
    activeDestination,
    activePageId,
    inspectorTab,
    journalDays,
  } = get();
  const todayIso = journalDays.find((d) => d.isToday)?.date;
  const effectiveTaskParams: TasksListParams = {
    ...taskListParams,
    filter: taskFilter,
  };
  const shouldFetchGraph = activeDestination === 'graph' || inspectorTab === 'graph';
  const fetchPageExtras =
    includePageScoped && activeDestination === 'page' && activePageId === targetPageId;

  const [tree, tasksRes, tagsRes, graphRes, dayCtxRes, pageExtras] = await Promise.all([
    client.call('tree.list', {}).catch(() => null),
    client.call('tasks.list', effectiveTaskParams).catch(() => null),
    client.call('tags.list', {}).catch(() => null),
    shouldFetchGraph ? client.call('graph.data', {}).catch(() => null) : Promise.resolve(null),
    includePageScoped && activeDestination === 'journal'
      ? client
          .call('journal.dayContext', todayIso ? { date: todayIso } : {})
          .catch(() => null)
      : Promise.resolve(null),
    fetchPageExtras
      ? Promise.all([
          client.call('page.backlinks', { pageId: targetPageId }).catch(() => null),
          client.call('page.outline', { pageId: targetPageId }).catch(() => null),
          client.call('page.richBlocks', { pageId: targetPageId }).catch(() => null),
          client.call('stats.summary', { pageId: targetPageId }).catch(() => null),
        ])
      : Promise.resolve(null),
  ]);

  if (isStale()) return;

  set((state) => ({
    ...(tree && !areTreeListsEqual(state.tree, tree) ? { tree } : {}),
    ...(tasksRes
      ? {
          taskSections: tasksRes.sections,
          taskCounts: tasksRes.counts,
          taskAvailableTags: tasksRes.availableTags ?? state.taskAvailableTags,
          taskAvailablePages: tasksRes.availablePages ?? state.taskAvailablePages,
        }
      : {}),
    ...(tagsRes && !areTagListsEqual(state.tags, tagsRes.tags) ? { tags: tagsRes.tags } : {}),
    ...(graphRes ? { graph: graphRes } : {}),
    ...(dayCtxRes ? { journalDayContext: dayCtxRes } : {}),
    ...(pageExtras && state.activeDestination === 'page' && state.activePageId === targetPageId
      ? {
          ...(pageExtras[0] ? { activePageBacklinks: pageExtras[0] } : {}),
          ...(pageExtras[1] ? { activePageOutline: pageExtras[1].items } : {}),
          ...(pageExtras[2] ? { activePageRichBlocks: pageExtras[2] } : {}),
          ...(pageExtras[3]
            ? {
                activePageStats: pageExtras[3].page ?? null,
                vaultStats: pageExtras[3].vault ?? state.vaultStats,
              }
            : {}),
        }
      : {}),
  }));

  if (!isStale() && isAndroidTauri(get().platform) && !get().isDocsVault) {
    await syncAndroidRemindersFromBackend(
      client,
      get().platform,
      get().settings,
      () => get().isDocsVault,
    );
  }
}

function scheduleDerivedRefresh(
  client: BrulionClient,
  expectedVaultPath: string,
  pageId: string,
  get: () => AppState,
  set: StoreSetter,
): void {
  const startEncryptionLockRevision = get().encryptionLockRevision;
  cancelPendingDerivedRefresh(true);
  const timer = setTimeout(() => {
    if (pendingDerivedRefresh?.timer === timer) {
      pendingDerivedRefresh = null;
    }
    void executeDerivedRefresh(
      client,
      expectedVaultPath,
      pageId,
      startEncryptionLockRevision,
      true,
      get,
      set,
    );
  }, DERIVED_REFRESH_DEBOUNCE_MS);
  pendingDerivedRefresh = {
    timer,
    client,
    vaultPath: expectedVaultPath,
    pageId,
    encryptionLockRevision: startEncryptionLockRevision,
  };
}
const androidReminderSyncGuard = createLatestWins();
let docsVaultTransitionInFlight = false;
const canvasLoadGuard = createLatestWins();
/** Begun with each save of a board and each answer: a board read meanwhile may be the old one. */
const canvasSaveGuard = createLatestWins();
const canvasFollowGuard = createLatestWins();

let canvasReading: Promise<void> = Promise.resolve();
/** Settles when the board that is being opened (`loadCanvas`), if any, is in the store or refused. */
export const canvasIsRead = (): Promise<void> => canvasReading;

/** The board as its file has it, never as it was before a save that is over by now. */
async function readCanvas(client: BrulionClient, canvasId: string): Promise<CanvasDocument> {
  for (;;) {
    const saves = canvasSaveGuard.watch();
    const board = await client.call('canvas.read', { canvasId });
    if (saves.isCurrent()) return board;
  }
}
/**
 * Whether the day selected in the calendar is still the opened notebook's to set: a notebook that
 * loads starts on its today, unless the user picked a day meanwhile (the one on show included) or
 * another notebook began to load.
 */
const calendarPickGuard = createLatestWins();
/**
 * Which task list request is the latest one. `loadTasks` and the lists taken again after a task
 * changes begin a new ticket; an answer (or a failure) that finds a newer request in charge is
 * dropped, so the filter, its params and the sections shown always come from the same, latest
 * request.
 */
const tasksLoadGuard = createLatestWins();
/**
 * Which `runSearch` is the latest one, a cleared query included: an older query answering later
 * (or failing) changes nothing.
 */
const searchGuard = createLatestWins();
const attachmentsLoadGuard = createLatestWins();
/**
 * The order of the lists of the agents' threads. A turn has the list read several times (a message
 * recorded, the turn's start and end), and a change of the notebook reads it with everything else:
 * the answer of a reading begun before an answer was recorded must not take it off the screen again.
 */
const agentsListOrder = createAnswerOrder();

/** The parts of the state a `tasks.list` answer fills. */
function taskListState(res: TasksListResult, fallbackQueryText: string) {
  return {
    taskSections: res.sections,
    taskCounts: res.counts,
    taskAvailableTags: res.availableTags ?? [],
    taskAvailablePages: res.availablePages ?? [],
    taskQueryText: res.queryText ?? fallbackQueryText,
  };
}

/**
 * Lists the tasks again after one changed, with the params in force when the list is asked for
 * (not those from before the change, which a filter chosen meanwhile has replaced). It takes part
 * in `tasksLoadGuard` like `loadTasks`: a newer list request wins over it, whichever answers last.
 */
async function relistTasks(
  client: BrulionClient,
  get: () => AppState,
  set: StoreSetter,
): Promise<void> {
  const ticket = tasksLoadGuard.begin();
  let res: TasksListResult;
  try {
    res = await client.call('tasks.list', get().taskListParams);
  } catch (error) {
    if (!ticket.isCurrent()) return;
    throw error;
  }
  if (!ticket.isCurrent()) return;
  set(taskListState(res, get().taskQueryText));
}

/**
 * Takes the external calendars' events again after a CalDAV change or sync, for the range the
 * calendar shows; before any was loaded, for the selected day's month. An answer that finds the
 * calendar on another range or another notebook open is dropped: `loadCalendar` lists the events
 * of the range it moves to.
 */
async function relistExternalEvents(get: () => AppState, set: StoreSetter): Promise<void> {
  const { calendarRange, selectedCalendarDate, vaultPath: expectedVaultPath } = get();
  const range = calendarRange ?? monthRangeForIsoDate(selectedCalendarDate);
  if (!range) return;
  const ext = await caldavListEvents(range.start, range.end);
  const { calendarRange: shown, vaultPath } = get();
  if (vaultPath !== expectedVaultPath) return;
  if (shown && (shown.start !== range.start || shown.end !== range.end)) return;
  set({
    externalCalendarEvents: ext.events,
    externalCalendarSummaries: ext.calendars,
  });
}

/**
 * Which `bootstrap()` the notebook's data belongs to. The second phase of a start (the data of
 * the views that are not the first one) answers after `ready`; an answer that finds a newer start
 * in charge — or another notebook, or a disposed store — is dropped.
 */
const bootstrapGuard = createLatestWins();
const aiConfigLoadGuard = createLatestWins();
const editorMutationGuard = createLatestWins();

interface InFlightEditorCommand {
  vaultPath: string;
  absorbed: boolean;
}

interface PendingOwnEditorEvent {
  vaultPath: string;
  expiresAt: number;
}

const OWN_EDITOR_EVENT_TTL_MS = 2000;
let inFlightEditorCommands: InFlightEditorCommand[] = [];
let pendingOwnEditorEvents: PendingOwnEditorEvent[] = [];

const coreRefreshGuard = createLatestWins();
let coreRefreshInFlight: Promise<void> | null = null;
let coreRefreshQueued = false;
let coreRefreshQueuedPromise: Promise<void> | null = null;
let coreRefreshQueuedResolve: (() => void) | null = null;
/**
 * The macro list's order of answers: `loadUserMacros`, `saveUserMacro` and `deleteUserMacro` each
 * take a ticket, and only the newest one sets the list. A change of notebook and `dispose`
 * invalidate every ticket, so an answer for the notebook that was left never lands in the next.
 */
const macrosGuard = createLatestWins();
/**
 * The list of sync conflicts' order of answers, kept as the macros' one: only the newest reading
 * sets the list, and none for a notebook that was left.
 */
const conflictsGuard = createLatestWins();
/**
 * The same for the extensions with their overlay, and for the items they add to the interface:
 * two lists, each with the newest request's answer, and none of a notebook that was left.
 */
const extensionsGuard = createLatestWins();
const contributionsGuard = createLatestWins();

/**
 * The questions of extensions whose answers are on their way: a second press answers nothing. The
 * questions themselves, not their serials: the VM and the shell each count their own.
 */
const answeringQuestions = new WeakSet<ExtensionQuestionDto>();

/** After this long without an end, a command or an answered question says that it goes on. */
const EXTENSION_WORKING_MS = 900;

/**
 * Runs `work`, and while it takes longer than a moment (a command that waits for an AI model may
 * take minutes) shows a toast that `name` is still working, until it has ended.
 */
export async function whileExtensionWorks<T>(
  get: () => AppState,
  name: string,
  work: () => Promise<T>,
  onSlow?: () => void,
): Promise<T> {
  const id = `ext-working-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
  let shown = false;
  const timer = setTimeout(() => {
    shown = true;
    onSlow?.();
    get().pushToast({
      id,
      message: translate(get().language, 'extCommandWorking', { name }),
      tone: 'neutral',
      durationMs: 0,
    });
  }, EXTENSION_WORKING_MS);
  try {
    return await work();
  } finally {
    clearTimeout(timer);
    if (shown) get().dismissToast(id);
  }
}

/** Opens the page an extension's message names (`button = { page = … }`), by its title. */
function openExtensionPage(get: () => AppState, name: string): void {
  const pages = get().tree?.folders.flatMap((folder) => folder.pages) ?? [];
  void get().openPage(resolvePageByWikilink(pages, name)?.id ?? name);
}

/** A tone as an extension writes it (docs/EXTENSIONS.md "Commands"), as a toast has it. */
export function extensionToastTone(tone: string | undefined, ok: boolean): ToastItem['tone'] {
  if (!ok || tone === 'error' || tone === 'danger') return 'danger';
  if (tone === 'success' || tone === 'warning') return tone;
  return 'neutral';
}

/** What the VM was last asked to follow (`followLuauExtensions`), and whether any Luau ran then. */
let luauFollowed = { key: '', ran: false };

const extTimersGuard = createLatestWins();
const EXT_NOTIFY_TOAST_PREFIX = 'ext-notify-';

function mapExtTimerDtoToGlobal(dto: ExtRunningTimerDto, nowMs: number): GlobalTimerItem {
  const durationSeconds = Math.max(1, dto.totalSeconds || dto.remainingSeconds || 1);
  return {
    id: dto.id,
    kind: 'quick',
    source: 'extension',
    extensionId: dto.extensionId,
    extensionTitle: dto.extensionTitle,
    timerId: dto.timerId,
    message: dto.message,
    subject: dto.label || dto.extensionTitle || dto.extensionId,
    durationSeconds,
    remainingSeconds: Math.max(0, dto.remainingSeconds),
    endAtMs: dto.endAtMs,
    state: dto.endAtMs <= nowMs ? 'done' : 'running',
  };
}

function clearExtensionTimersPatch(
  state: Pick<AppState, 'activeTimers' | 'primaryTimerId'>,
): Partial<AppState> {
  const hasExt = state.activeTimers.some((tm) => tm.source === 'extension');
  if (!hasExt) return {};
  const next = state.activeTimers.filter((tm) => tm.source !== 'extension');
  const primaryStillExists =
    state.primaryTimerId !== null && next.some((tm) => tm.id === state.primaryTimerId);
  return {
    activeTimers: next,
    primaryTimerId: primaryStillExists ? state.primaryTimerId : (next[0]?.id ?? null),
  };
}

function clearExtensionNotifyToasts(toasts: ToastItem[]): ToastItem[] {
  const removed = toasts.filter((toast) => toast.id.startsWith(EXT_NOTIFY_TOAST_PREFIX));
  if (removed.length === 0) return toasts;
  for (const toast of removed) {
    clearToastTimer(toast.id);
  }
  return toasts.filter((toast) => !toast.id.startsWith(EXT_NOTIFY_TOAST_PREFIX));
}

function replaceExtensionTimers(
  get: () => AppState,
  set: StoreSetter,
  event: ExtTimersEventDto,
  options: { invalidateHydration: boolean },
): void {
  if (options.invalidateHydration) {
    extTimersGuard.invalidate();
  }
  if (get().lockStatus.locked || !get().vaultPath) {
    set((state) => clearExtensionTimersPatch(state));
    return;
  }
  const nowMs = Date.now();
  const extTimers = event.timers.map((dto) => mapExtTimerDtoToGlobal(dto, nowMs));
  set((state) => {
    const builtin = state.activeTimers.filter((tm) => tm.source !== 'extension');
    const next = [...builtin, ...extTimers];
    const primaryStillExists =
      state.primaryTimerId !== null && next.some((tm) => tm.id === state.primaryTimerId);
    return {
      activeTimers: next,
      primaryTimerId: primaryStillExists ? state.primaryTimerId : (next[0]?.id ?? null),
    };
  });
}

const disabledTabsReconcileGuard = createLatestWins();
let disabledTabsReconcileInFlight: Promise<void> | null = null;

function resetCoreRefreshCoordination(): void {
  coreRefreshGuard.invalidate();
  coreRefreshInFlight = null;
  coreRefreshQueued = false;
  const pendingResolve = coreRefreshQueuedResolve;
  coreRefreshQueuedPromise = null;
  coreRefreshQueuedResolve = null;
  pendingResolve?.();
  disabledTabsReconcileGuard.invalidate();
  disabledTabsReconcileInFlight = null;
  inFlightEditorCommands = [];
  pendingOwnEditorEvents = [];
  isCoreBehindCanvas = false;
  editorMutationGuard.invalidate();
  cancelPendingDerivedRefresh(true);
  androidReminderSyncGuard.invalidate();
}

interface ReconcileDisabledTabsOptions {
  /**
   * When true, ensure the shown view matches the resulting enabled active tab (used when
   * reacting to tab selection, tab closing, page deletion, or initial bootstrap). When false,
   * only navigate if the active tab itself was closed/disabled or the shown view is disabled.
   */
  alignActiveView?: boolean;
}

type StoreSetter = (
  partial:
    | AppState
    | Partial<AppState>
    | ((state: AppState) => AppState | Partial<AppState>),
) => void;

async function runDisabledExtensionReconcilePass(
  client: BrulionClient,
  epoch: LatestTicket,
  get: () => AppState,
  set: StoreSetter,
  options: ReconcileDisabledTabsOptions,
): Promise<void> {
  if (!epoch.isCurrent() || get().client !== client) return;

  set((state) => {
    const nextBack = state.historyBack.filter((entry) => targetIsEnabled(state, entry));
    const nextForward = state.historyForward.filter((entry) => targetIsEnabled(state, entry));
    const shouldCloseQuestion =
      state.extensionQuestion !== null &&
      !isExtensionRunnable(
        state.extensions,
        state.extensionOverlay,
        state.extensionQuestion.extensionId,
      );
    if (
      nextBack.length === state.historyBack.length &&
      nextForward.length === state.historyForward.length &&
      !shouldCloseQuestion
    ) {
      return state;
    }
    return {
      historyBack: nextBack,
      historyForward: nextForward,
      ...(shouldCloseQuestion ? { extensionQuestion: null, extensionQuestionNative: null } : {}),
    };
  });

  let latestTabs = get().tabs;
  let latestActiveTabId = get().activeTabId;
  const disabledTabIds = latestTabs
    .filter((tab) => !targetIsEnabled(get(), tab.target))
    .map((tab) => tab.id);
  let closedActiveTab = false;
  let tabsChanged = false;

  for (const tabId of disabledTabIds) {
    if (!epoch.isCurrent() || get().client !== client) return;
    const liveTab = latestTabs.find((candidate) => candidate.id === tabId);
    if (!liveTab || targetIsEnabled(get(), liveTab.target)) {
      continue;
    }
    if (liveTab.id === latestActiveTabId) {
      closedActiveTab = true;
    }
    if (liveTab.pinned) {
      const unpinned = await client
        .call('tabs.pin', { tabId: liveTab.id, pinned: false })
        .catch(() => null);
      if (!epoch.isCurrent() || get().client !== client) return;
      if (unpinned) {
        latestTabs = unpinned.tabs;
        latestActiveTabId = unpinned.activeTabId;
      }
    }
    const closed = await client.call('tabs.close', { tabId: liveTab.id });
    if (!epoch.isCurrent() || get().client !== client) return;
    latestTabs = closed.tabs;
    latestActiveTabId = closed.activeTabId;
    tabsChanged = true;
  }

  if (tabsChanged) {
    set({ tabs: latestTabs, activeTabId: latestActiveTabId });
  }

  let after = get();
  if (!epoch.isCurrent() || after.client !== client) return;
  let activeTab = after.tabs.find((tab) => tab.id === after.activeTabId);
  const currentViewDisabled = !targetIsEnabled(after, currentTargetFromState(after));
  const activeTabDisabled = activeTab ? !targetIsEnabled(after, activeTab.target) : false;

  if (closedActiveTab || currentViewDisabled || activeTabDisabled || options.alignActiveView) {
    // When the active tab or shown view itself belonged to a disabled extension, prefer an
    // existing journal tab (matching `bootstrap`'s fallback semantics) before falling back to
    // whatever healthy neighbor tab became active.
    if (closedActiveTab || currentViewDisabled || activeTabDisabled) {
      const journalTab = after.tabs.find((tab) => tab.target.destination === 'journal');
      if (journalTab && journalTab.id !== after.activeTabId) {
        const selected = await client.call('tabs.select', { tabId: journalTab.id });
        if (!epoch.isCurrent() || get().client !== client) return;
        set({ tabs: selected.tabs, activeTabId: selected.activeTabId });
        after = get();
        activeTab = after.tabs.find((tab) => tab.id === after.activeTabId);
      }
    }

    if (activeTab && targetIsEnabled(after, activeTab.target)) {
      if (!showsTarget(after, activeTab.target)) {
        await get().navigate(activeTab.target, { openTab: false, recordHistory: false });
      }
    } else {
      await get().navigate({ destination: 'journal' }, { recordHistory: false });
    }
  }
}

/**
 * Serialize disabled-extension tab/view/history cleanup so concurrent `toggleExtension` and
 * `extensions.changed` paths cannot race on `tabs.close` or `navigate`.
 */
function reconcileDisabledExtensionState(
  client: BrulionClient,
  get: () => AppState,
  set: StoreSetter,
  options: ReconcileDisabledTabsOptions = {},
): Promise<void> {
  const epoch = disabledTabsReconcileGuard.watch();
  const prev = disabledTabsReconcileInFlight;
  const run = (async () => {
    if (prev) {
      await prev.catch(() => {});
    }
    if (!epoch.isCurrent() || get().client !== client) {
      return;
    }
    await runDisabledExtensionReconcilePass(client, epoch, get, set, options);
  })();
  const tracked = run.finally(() => {
    if (disabledTabsReconcileInFlight === tracked) {
      disabledTabsReconcileInFlight = null;
    }
  });
  disabledTabsReconcileInFlight = tracked;
  return tracked;
}

function consumeOwnEditorVaultEvent(vaultPath: string, reason: string): boolean {
  if (reason !== 'pages' && reason !== 'journal') {
    return false;
  }
  const unabsorbedFlight = inFlightEditorCommands.find(
    (entry) => !entry.absorbed && (!entry.vaultPath || entry.vaultPath === vaultPath),
  );
  if (unabsorbedFlight) {
    unabsorbedFlight.absorbed = true;
    return true;
  }
  const now = Date.now();
  pendingOwnEditorEvents = pendingOwnEditorEvents.filter((entry) => entry.expiresAt > now);
  const pendingIdx = pendingOwnEditorEvents.findIndex(
    (entry) => !entry.vaultPath || entry.vaultPath === vaultPath,
  );
  if (pendingIdx >= 0) {
    pendingOwnEditorEvents.splice(pendingIdx, 1);
    return true;
  }
  return false;
}

/**
 * A board on the screen saves after every pause in the work on it, and the answer has all of the board
 * already: nothing is read again for that (`vault.changed` with the reason `canvas`). The tree, the
 * tags and the rest do not know of the last saves then: they are read once the board is left.
 */
let isCoreBehindCanvas = false;

/** The files of the notebook at `vaultPath` changed: what is shown of them is read again. */
function followNotebook(get: () => AppState, vaultPath: string): void {
  // A locked shell answers nothing of the notebook: `unlockVault` reads it again.
  if (get().lockStatus.locked) return;
  isCoreBehindCanvas = false;
  readNotebookAgain(get, 'a change of its files');
  followHabits(get);
  // (The shell tells of a notebook it opened before it answers the call that opened it: the boards
  // here are of the one before then. Those of the new one follow the answer: `boardsFollowStore`.)
  if (vaultPath !== get().vaultPath) return;
  retryRefusedBoards();
  followBoard(get);
}

/** A start that finds another notebook open than this window had: its board is no board of that one. */
function boardOfNotebook(
  vaultPath: string,
): Partial<Pick<AppState, 'activeCanvas' | 'canvasRequestedId'>> {
  if (useAppStore.getState().vaultPath === vaultPath) return {};
  canvasLoadGuard.invalidate();
  return { activeCanvas: null, canvasRequestedId: null };
}

/** The board on the screen is read again, as the rest of the notebook. */
function followBoard(get: () => AppState): void {
  if (get().activeDestination === 'canvas') void get().followCanvas();
}

/** The editors a navigation of the main view takes off the screen; the split pane stays. */
function isInMainView({ place }: SourceEditor): boolean {
  return place !== 'split';
}

/**
 * A page renamed or moved: the drafts kept for it go with it. What it answers is set in one update
 * with the page's new id, so that the views that show it see both at once.
 */
function pageGotAnotherId(
  get: () => AppState,
  from: string,
  to: string,
): Partial<Pick<AppState, 'lastPageRename'>> {
  if (from === to) return {};
  const { vaultPath } = get();
  renamePageDrafts(vaultPath, from, to);
  renameDrawingDraftTarget(vaultPath, from, to);
  return { lastPageRename: { from, to } };
}

/**
 * Notes of the notebook `vaultPath` were deleted: what is typed in them, about them and for them goes
 * along, and so do their places on the screen. (Where the main view goes is up to the caller.)
 */
function leaveDeletedPages(
  get: () => AppState,
  set: StoreSetter,
  vaultPath: string | null,
  pageIds: string[],
): void {
  for (const pageId of pageIds) forgetPageDrafts(vaultPath, pageId);
  // (The notebook that was opened meanwhile may have notes of the same names.)
  if (get().vaultPath !== vaultPath) return;
  for (const pageId of pageIds) dropSources(pageId);
  const isGone = (pageId?: string | null) => !!pageId && pageIds.includes(pageId);
  const isLeft = ({ destination, pageId }: NavigateTarget) =>
    destination !== 'page' || !isGone(pageId);
  set((state) => ({
    ...nextWidgetRevisionPatch(state),
    ...(isGone(state.drawingInsertTargetPageId) ? { drawingInsertTargetPageId: null } : {}),
    ...(isGone(state.splitPageId) ? { splitPageId: null, splitPage: null } : {}),
    stackedPages: state.stackedPages.filter((card) => !isGone(card.id)),
    historyBack: state.historyBack.filter(isLeft),
    historyForward: state.historyForward.filter(isLeft),
  }));
}

/** The editor of this day in the journal's stream: it does not follow the note to another name. */
function isDay(pageId: string): (editor: SourceEditor) => boolean {
  return ({ place, note }) => place === 'day' && note().id === pageId;
}

function isInSplitPane({ place }: SourceEditor): boolean {
  return place === 'split';
}

function navigationLeaves(editor: SourceEditor, target: NavigateTarget): boolean {
  if (!isInMainView(editor)) return false;
  return editor.place === 'day'
    ? target.destination !== 'journal'
    : target.destination !== 'page' ||
        stripPageTargetFragment(target.pageId ?? '') !== editor.note().id;
}

/** The number of the last `cleanup.scan` asked for. */
let cleanupScanNumber = 0;

/** What is typed goes to the shell before the window does. (One whose notebook is not open keeps it.) */
async function flushBeforeLeaving(ms: number): Promise<void> {
  const { notebookIsAway } = useAppStore.getState();
  const saves = notebookIsAway ? draftSavesOnTheirWay() : flushActiveEdits();
  await settleWithin([...saves, ...sendsOnTheirWay()], ms);
}

const flushActiveEditorBeforeQuit = (): Promise<void> => flushBeforeLeaving(500);

/**
 * The drafts the user said may go with a quit, as they were then (not for a window's own close).
 * A draft that changed since is a new object and is asked about again.
 */
let quitLetGoDrafts = new WeakSet<object>();

function quitDraftsToAskAbout(): UnsavedDraft[] {
  return draftsToAskAbout().filter(
    ({ work }) => !work.every((draft) => quitLetGoDrafts.has(draft)),
  );
}

function letGoOfDraftsForQuit(): void {
  for (const { work } of unsavedDrafts()) work.forEach((draft) => quitLetGoDrafts.add(draft));
}

function keepQuitDraftsAgain(): void {
  quitLetGoDrafts = new WeakSet();
}

/**
 * The app or a window closes, and what was typed was just tried: whether the user is not to be asked
 * first about what is lost with it: a text that could not be saved, and the drafts of every notebook
 * (`draftsToAskAbout`, plus `quitLetGoDrafts` during a quit). (Behind the lock the lock screen asks,
 * naming no note.)
 */
function mayLeaveWindow({
  staysWhenSaved = false,
  isQuit = false,
} = {}): true | Promise<boolean> {
  const answer = useAppStore.getState().notebookIsAway
    ? mayLeaveAway(staysWhenSaved, isQuit)
    : leaveSources(undefined, {
        isTried: true,
        staysWhenSaved,
        drafts: isQuit ? quitDraftsToAskAbout : draftsToAskAbout,
      });
  if (answer === true) return true;
  return answer.then((leave) => {
    // They are there until the window or the app ends: who asks again on the way there is told
    // nothing more. What was let go of for a quit counts for the quit alone, so closing a window by
    // its own button while another window still answers the quit asks again.
    if (leave) {
      if (isQuit) letGoOfDraftsForQuit();
      else letGoOfDrafts();
    }
    return leave;
  });
}

/** The same of a note's window whose notebook is not open. */
function mayLeaveAway(staysWhenSaved: boolean, isQuit: boolean): true | Promise<boolean> {
  const { keptTextIsLetGo, toasts, activePage, language } = useAppStore.getState();
  const isTextOnScreen = unsavedTexts().length > 0;
  const holdsText =
    !(isQuit && keptTextIsLetGo) && (toasts.some(holdsNotSavedText) || isTextOnScreen);
  // (The table being typed for the note on the screen is one of its texts already.)
  const baseDrafts = isQuit ? quitDraftsToAskAbout : draftsToAskAbout;
  const drafts = () =>
    baseDrafts().filter(
      ({ kind, pageId }) => !(isTextOnScreen && kind === 'table' && pageId === activePage?.id),
    );
  if (!holdsText && drafts().length === 0) return true;
  const text = {
    id: activePage?.id ?? '',
    title: activePage?.title || translate(language, 'untitledPage'),
    refusal: { code: 'other_vault', message: translate(language, 'notebookNotOpen') },
  };
  return askAboutTexts(holdsText ? [text] : [], drafts, { staysWhenSaved });
}

/**
 * The app quits (`mayLeaveWindow`). Only the user's own answer quits it once they are asked: they
 * may be at work in another window by the time the text gets saved.
 */
function mayQuit(): true | Promise<boolean> {
  const answer = mayLeaveWindow({ staysWhenSaved: true, isQuit: true });
  if (answer === true || !useAppStore.getState().notebookIsAway) return answer;
  return answer.then((leave) => {
    // The shell asks every window once more before it quits: this one says nothing again then.
    useAppStore.setState({ keptTextIsLetGo: leave });
    return leave;
  });
}

/**
 * The quit is off: a window was told to stay. What was let go of for it is there as before, and the
 * next quit asks about it anew; a question still open for it (`isAsking`) goes unanswered.
 */
function quitIsOff(isAsking: boolean): void {
  useAppStore.setState({ keptTextIsLetGo: false });
  keepQuitDraftsAgain();
  keepDraftsAgain();
  if (isAsking) useUnsavedSources.getState().answer(false);
}

export function buildLiveUiStatePayload(state: AppState): IpcLiveUiStatePayload {
  const win = typeof window !== 'undefined' ? window : undefined;
  const width = win && Number.isFinite(win.innerWidth) ? Math.max(0, Math.round(win.innerWidth)) : 0;
  const height =
    win && Number.isFinite(win.innerHeight) ? Math.max(0, Math.round(win.innerHeight)) : 0;
  const touch =
    typeof win?.matchMedia === 'function'
      ? win.matchMedia('(pointer: coarse)').matches
      : typeof navigator !== 'undefined' && (navigator.maxTouchPoints ?? 0) > 0;
  const narrow = width > 0 && width < 768;
  const sidePanel = narrow
    ? state.mobileInspectorOpen
    : state.inspectorOpen || state.splitPageId !== null;
  const activePageId = typeof state.activePage?.id === 'string' ? state.activePage.id : '';
  const date =
    state.activeDestination === 'calendar'
      ? (state.selectedCalendarDate ?? '')
      : state.activeDestination === 'journal'
        ? activePageId.startsWith('journal:')
          ? activePageId.slice('journal:'.length)
          : state.todaySummary?.date || state.calendarToday || ''
        : '';
  return {
    destination: state.activeDestination ?? 'journal',
    pageId: activePageId,
    pageTitle: typeof state.activePage?.title === 'string' ? state.activePage.title : '',
    focused: typeof document !== 'undefined' ? document.hasFocus() : true,
    sidePanel,
    width,
    height,
    touch,
    date,
    tag: state.activeDestination === 'tags' ? (state.activeTag ?? '') : '',
    extensionId:
      state.activeDestination === 'extension' ? (state.activeExtensionId ?? '') : '',
    viewId:
      state.activeDestination === 'extension' ? (state.activeExtensionViewId ?? '') : '',
  };
}

function subscribeLiveUiStateReporting(): () => void {
  if (!isTauriRuntime()) return () => {};
  let lastKey = '';
  const push = () => {
    const payload = buildLiveUiStatePayload(useAppStore.getState());
    const key = JSON.stringify(payload);
    if (key === lastKey) return;
    lastKey = key;
    void ipcReportUiState(payload);
  };
  push();
  const unsubStore = useAppStore.subscribe(() => {
    push();
  });
  const onWindowChange = () => push();
  if (typeof window !== 'undefined') {
    window.addEventListener('resize', onWindowChange);
    window.addEventListener('focus', onWindowChange);
    window.addEventListener('blur', onWindowChange);
  }
  return () => {
    unsubStore();
    if (typeof window !== 'undefined') {
      window.removeEventListener('resize', onWindowChange);
      window.removeEventListener('focus', onWindowChange);
      window.removeEventListener('blur', onWindowChange);
    }
  };
}

const subscribeQuit = () =>
  subscribeQuitRequested(flushActiveEditorBeforeQuit, mayQuit, quitIsOff);

/**
 * Before this window closes: saves what is typed; `false` when the user stays with it. `onAsk`: they
 * are being asked, which takes as long as they like.
 */
export async function leaveWindow(onAsk?: () => void): Promise<boolean> {
  await flushBeforeLeaving(1000);
  const leave = mayLeaveWindow();
  if (leave !== true) onAsk?.();
  return leave;
}

/**
 * What is typed and not saved yet goes to the shell while it still has the keys. The lock waits for
 * the answers (the shell takes its calls in no fixed order), but not for long.
 */
async function flushActiveEditsBeforeLock(): Promise<void> {
  await settleWithin(flushActiveEdits(), 1000);
}

/** When the shell last heard that the user is here: its idle lock counts from then. */
let lastLockActivityAt = 0;

/** The app was left, until the shell has heard of it: that waits for the saves (`lock.activity`). */
let leavingTold: Promise<void> = Promise.resolve();

/**
 * Text typed and not saved yet goes into its note first: a replace, its preview and its undo work
 * on the files, and a file saved in between is one they leave alone.
 */
async function saveOpenEditors(): Promise<void> {
  await settleWithin(flushActiveEdits(), 3000);
}

/**
 * Before another notebook is opened: what is typed goes into the one it was typed for, and the user
 * is asked about what cannot be saved, and about the drafts that are lost with it (`isLost`): those
 * of encrypted notes go with their keys, the others wait for their notebook, and so does a quick
 * capture, whatever it is for. `false`: they stay.
 */
async function leaveNotebook(
  isLost: (draft: UnsavedDraft) => boolean = ({ kind, secret }) => secret && kind !== 'capture',
): Promise<boolean> {
  await saveOpenEditors();
  return leaveSources(undefined, {
    isTried: true,
    drafts: () => unsavedDrafts().filter(isLost),
  });
}

/**
 * Reads the conflicts again, if there are or were any, and, when others are there now, the
 * notifications that name them. A locked shell answers none of it: the unlock follows them.
 */
async function followConflicts(get: () => AppState): Promise<void> {
  const { lockStatus, syncStatus, conflicts } = get();
  if (lockStatus.locked || (syncStatus.conflictCount === 0 && conflicts.length === 0)) return;
  const ids = () =>
    get()
      .conflicts.map((entry) => entry.id)
      .join('\n');
  const before = ids();
  try {
    await get().loadConflicts();
    if (ids() !== before) await get().loadNotifications();
  } catch (err) {
    // The next change, a sync or the opened list of conflicts reads them again.
    void diagLogEvent(
      'sync',
      'warning',
      `the conflicts could not be read after a change: ${normalizeRpcError(err).message}`,
    );
  }
}

/** Settles once the last `encryption.locked` is on the screen: saved, then taken out. */
let notesLockShown: Promise<void> = Promise.resolve();

/**
 * When the user last typed or moved in a window that shows an encrypted text, on both clocks: the
 * wall clock can be set back, the other may stand still while the computer sleeps.
 */
let encryptedTextUsedAt: { wall: number; mono: number } | null = null;

/** The user typed or moved in this window while it shows an encrypted text (told with each tick). */
export function markEncryptedTextUsed(): void {
  encryptedTextUsedAt = { wall: Date.now(), mono: performance.now() };
}

function encryptedTextUse(): { encryptedNotesIdleMs?: number } {
  if (!encryptedTextUsedAt) return {};
  const { wall, mono } = encryptedTextUsedAt;
  const ago = Math.max(0, Date.now() - wall, performance.now() - mono);
  return { encryptedNotesIdleMs: Math.round(ago) };
}

function nextWidgetRevisionPatch(state: {
  isDocsVault: boolean;
  widgetRevision: number;
}): { widgetRevision?: number } {
  return state.isDocsVault ? {} : { widgetRevision: state.widgetRevision + 1 };
}

/**
 * Replaces the phone's native schedule with the notes' reminders in `items` and the cached
 * calendars' alarms in `calendarAlarms`, and sends the app's reminder settings along (the snooze
 * length, the missed toggle, the Silent / Vibrate sound modes): the native side applies those
 * itself while the page is closed.
 */
async function syncAndroidRemindersBestEffort(
  platform: PlatformKind,
  items: CalendarItem[],
  settings?: AppSettingsSnapshot | null,
  isDocsVault?: () => boolean,
  calendarAlarms: AndroidReminderInput[] = [],
): Promise<void> {
  if (!isAndroidTauri(platform) || isDocsVault?.() || docsVaultTransitionInFlight) {
    return;
  }
  try {
    const nativeSettings = settings ? androidReminderSettingsFrom(settings) : undefined;
    if (settings && !settings.remindersEnabled) {
      await scheduleAndroidReminders([], nativeSettings).catch(() => {});
      return;
    }
    const reminders = mergeAndroidReminders(
      buildAndroidRemindersFromCalendar(items, Date.now(), settings?.alarmRingMinutes),
      calendarAlarms,
    );
    await scheduleAndroidReminders(reminders, nativeSettings).catch(() => {});
  } catch {
    // Best-effort native reminder sync; never crash UI flows.
  }
}

/** The path of a calendar event's notification: `calendar:` + the event's day (ISO). */
const ANDROID_CALENDAR_ACTIVATION_PREFIX = 'calendar:';

/**
 * Opens what a tapped Android notification points at: the reminder's note at its line, or — for an
 * alarm of a CalDAV event, whose path is `calendar:<day>` — the calendar on that day.
 */
function openAndroidActivation(activation: AndroidActivation, get: () => AppState): void {
  if (!activation.path || !get().vaultPath) {
    return;
  }
  if (activation.path.startsWith(ANDROID_CALENDAR_ACTIVATION_PREFIX)) {
    const day = activation.path.slice(ANDROID_CALENDAR_ACTIVATION_PREFIX.length).trim();
    void get()
      .navigate({
        destination: 'calendar',
        ...(/^\d{4}-\d{2}-\d{2}$/.test(day) ? { date: day } : {}),
      })
      .catch(() => {});
    return;
  }
  const line =
    typeof activation.line === 'number' && Number.isFinite(activation.line) && activation.line >= 0
      ? activation.line
      : undefined;
  void get()
    .openPage(activation.path, line !== undefined ? { line } : undefined)
    .catch(() => {});
}

/**
 * After an event of a CalDAV calendar was added, changed or deleted on this device: the phone's
 * schedule is built again, since the event's alarm (`VALARM`) is part of it. Best effort, not
 * waited for.
 */
function resyncAndroidCalendarAlarms(get: () => AppState): void {
  const { client, platform, settings } = get();
  void syncAndroidRemindersFromBackend(client, platform, settings, () => get().isDocsVault);
}

async function syncAndroidRemindersFromBackend(
  client: BrulionClient | null,
  platform: PlatformKind,
  settings?: AppSettingsSnapshot | null,
  isDocsVault?: () => boolean,
): Promise<void> {
  if (!isAndroidTauri(platform) || !client || isDocsVault?.() || docsVaultTransitionInFlight) {
    return;
  }
  const syncTicket = androidReminderSyncGuard.begin();
  if (settings && !settings.remindersEnabled) {
    if (isDocsVault?.() || docsVaultTransitionInFlight) {
      return;
    }
    await scheduleAndroidReminders([], androidReminderSettingsFrom(settings)).catch(() => {});
    return;
  }
  try {
    const todayIso = currentIsoDate();
    const endIso = addIsoDays(todayIso, 90);
    // The notes' reminders come from the shell's calendar, the alarms of the cached CalDAV
    // calendars from the native shell (they are not part of `calendar.range`).
    const [res, calendarAlarms] = await Promise.all([
      client.call('calendar.range', {
        start: todayIso,
        end: endIso,
        view: 'month',
      }),
      fetchAndroidCaldavAlarms(),
    ]);
    if (!syncTicket.isCurrent() || isDocsVault?.() || docsVaultTransitionInFlight) {
      return;
    }
    await syncAndroidRemindersBestEffort(
      platform,
      res.items,
      settings,
      isDocsVault,
      calendarAlarms,
    );
  } catch {
    // Best-effort native reminder sync; never crash UI flows.
  }
}

function combineCleanups(cleanups: Array<() => void>): (() => void) | null {
  if (cleanups.length === 0) {
    return null;
  }
  return () => {
    for (const fn of cleanups) {
      try {
        fn();
      } catch {
        // Ignore teardown errors during cleanup.
      }
    }
  };
}

const BORDERLESS_SHEET_STORAGE_KEY = 'brulion.borderlessSheet';
const RESTRICTED_MODE_STORAGE_KEY = 'brulion.restrictedMode';

function readPersistedRestrictedMode(): boolean {
  try {
    if (typeof window !== 'undefined' && typeof window.localStorage !== 'undefined') {
      const stored = window.localStorage.getItem(RESTRICTED_MODE_STORAGE_KEY);
      if (stored === 'false') return false;
      if (stored === 'true') return true;
    }
  } catch {
    // Ignore restricted storage access and default to safe restricted mode.
  }
  return true;
}

function normalizeUpcomingReminderCountdown(
  reminder: UpcomingReminder | null,
): UpcomingReminder | null {
  if (!reminder) return null;
  const fixed = normalizePolishCountdown(reminder.countdown);
  return fixed === reminder.countdown ? reminder : { ...reminder, countdown: fixed };
}

function scrollToDomFragment(fragment: string): boolean {
  if (typeof document === 'undefined') return false;
  const clean = fragment.trim();
  if (!clean) return false;
  const cssEscape = (val: string) =>
    typeof CSS !== 'undefined' && typeof CSS.escape === 'function'
      ? CSS.escape(val)
      : val.replace(/["\\]/g, '\\$&');

  if (clean.startsWith('^')) {
    const refId = clean.slice(1).trim();
    if (!refId) return false;
    const escaped = cssEscape(refId);
    const direct =
      document.querySelector<HTMLElement>(`[data-block-ref-id="${escaped}"]`) ??
      document.querySelector<HTMLElement>(`[data-block-id="${escaped}"]`);
    if (direct) {
      direct.scrollIntoView({ behavior: 'smooth', block: 'center' });
      return true;
    }
    const rows = document.querySelectorAll<HTMLElement>('.block-row, .reading-block');
    for (const row of rows) {
      const txt = row.textContent ?? '';
      if (txt.includes(`^${refId}`) || txt.includes(`id:: ${refId}`)) {
        row.scrollIntoView({ behavior: 'smooth', block: 'center' });
        return true;
      }
    }
    return false;
  }

  const slug = slugifyHeading(clean);
  const escapedSlug = cssEscape(slug);
  const byAttr =
    document.getElementById(`heading-${slug}`) ??
    document.getElementById(slug) ??
    document.querySelector<HTMLElement>(`[data-heading-slug="${escapedSlug}"]`);
  if (byAttr) {
    byAttr.scrollIntoView({ behavior: 'smooth', block: 'center' });
    return true;
  }
  const headings = document.querySelectorAll<HTMLElement>('h1, h2, h3, h4, h5, h6');
  for (const h of headings) {
    if (slugifyHeading(h.textContent ?? '') === slug) {
      h.scrollIntoView({ behavior: 'smooth', block: 'center' });
      return true;
    }
  }
  return false;
}

/** The latest search for a fragment that is not drawn yet; a newer one or leaving the page ends it. */
let fragmentScroll = 0;

function cancelScrollToFragment(): void {
  fragmentScroll += 1;
}

function scheduleScrollToFragment(fragment: string): void {
  if (!fragment.trim() || typeof window === 'undefined') return;
  cancelScrollToFragment();
  const scroll = fragmentScroll;
  let attempts = 0;
  const tryScroll = () => {
    if (scroll !== fragmentScroll || scrollToDomFragment(fragment)) return;
    attempts += 1;
    if (attempts < 6) {
      window.setTimeout(tryScroll, 80);
    }
  };
  if (typeof requestAnimationFrame === 'function') {
    requestAnimationFrame(() => tryScroll());
  } else {
    window.setTimeout(tryScroll, 0);
  }
}

function readPersistedBorderlessSheet(): boolean {
  try {
    if (typeof window !== 'undefined' && typeof window.localStorage !== 'undefined') {
      const stored = window.localStorage.getItem(BORDERLESS_SHEET_STORAGE_KEY);
      if (stored === 'false') return false;
      if (stored === 'true') return true;
    }
  } catch {
    // Ignore restricted storage access and keep clean borderless default.
  }
  return true;
}

function syncBorderlessSheetAttribute(enabled: boolean): void {
  if (typeof document !== 'undefined') {
    document.documentElement.dataset.borderlessSheet = enabled ? 'true' : 'false';
  }
}

/** The reply of an AI turn that failed: what had been written before it broke off, then the error. */
function failedAiReplyText(language: UiLanguage, partialText: string, message: string): string {
  const notice = translate(language, 'agentsAiErrorReply', { message });
  const partial = partialText.trimEnd();
  return partial ? `${partial}\n\n${notice}` : notice;
}

const INITIAL_BORDERLESS_SHEET = readPersistedBorderlessSheet();
syncBorderlessSheetAttribute(INITIAL_BORDERLESS_SHEET);

/** Whether an encrypted note is shown with its text (`unlocked` is absent on older answers). */
export function isOpenEncryptedPage(page: PageDetail | null): boolean {
  return Boolean(page?.encrypted) && page?.unlocked !== false;
}

/** A page that shows a locked note: no answer that was on its way puts the text back. */
function isLockedEncryptedPage(page: PageDetail): boolean {
  return Boolean(page.encrypted) && page.unlocked === false;
}

/** The properties a change answered with, on the page if it is shown and was not locked since. */
function shownProperties(
  state: AppState,
  pageId: string,
  { properties, locked }: PagePropertiesResult,
): Partial<AppState> {
  if (locked) return {};
  const shown = (page: PageDetail | null) =>
    page?.id === pageId && !isLockedEncryptedPage(page) ? { ...page, properties } : page;
  return { activePage: shown(state.activePage), splitPage: shown(state.splitPage) };
}

/** Whether the store holds decrypted text: of an encrypted note, or of a passage. */
export function showsEncryptedText(state: AppState): boolean {
  return (
    isOpenEncryptedPage(state.activePage) ||
    isOpenEncryptedPage(state.splitPage) ||
    state.stackedPages.some((card) => card.encrypted && card.content !== '') ||
    Boolean(state.activePageEncryption?.inlineSpans.some((s) => s.decryptedText !== undefined))
  );
}

/** A day of the journal after a change; the text of an encrypted one is on its page alone. */
function dayWithBlocks(day: JournalDay, blocks: JournalDay['blocks']): JournalDay {
  return day.encrypted ? day : { ...day, blocks };
}

/** An encrypted note's page with all of its decrypted text taken out. */
function blankLockedPage(page: PageDetail): PageDetail {
  return { ...page, unlocked: false, content: '', blocks: [], properties: [], tags: [] };
}

/** What is shown beside a page, without anything of its text. */
const NOTHING_OF_A_PAGE = {
  activePageOutline: [],
  activePageRichBlocks: null,
  activePageBacklinks: { linked: [], unlinked: [], outgoing: [], outgoingUnlinked: [] },
  activePageStats: null,
  activePageComments: null,
};

/** The encryption of a page whose passages are locked. */
function lockedEncryption(
  encryption: EncryptionStatusResult,
  keyringCount: number,
): EncryptionStatusResult {
  return {
    ...encryption,
    isUnlocked: false,
    keyringCount,
    inlineSpans: encryption.inlineSpans.map((span) => ({ ...span, decryptedText: undefined })),
  };
}

/** Clears any half-typed Vim Ex/search command line or pending Normal operator from the store. */
function clearVimCommandPatch(state: AppState): Partial<AppState> {
  if (state.vimCommandBuffer.length === 0) return {};
  return {
    vimCommandBuffer: '',
    ...(state.vimStatusText === state.vimCommandBuffer
      ? { vimMode: 'normal', vimStatusText: 'NORMAL' }
      : state.vimStatusText === `NORMAL (${state.vimCommandBuffer})`
        ? { vimStatusText: 'NORMAL' }
        : {}),
  };
}

/**
 * What locking encrypted notes takes out of the store, so no decrypted text stays on screen or in
 * memory: for every page `locks` names, the active page and everything derived from it (outline,
 * rich blocks, backlinks' snippets, stats, comments, history, QR), the split pane and the sidebar
 * stack's card; and, when `spansLocked`, the active page's inline encrypted spans' text
 * (`keyringCount`: how many keys stay unlocked). What a component keeps for itself goes with
 * `encryptionLockRevision`.
 */
function scrubLockedNotes(
  state: AppState,
  locks: (pageId: string, encrypted: boolean) => boolean,
  spansLocked: boolean,
  keyringCount: number,
): Partial<AppState> {
  const active = state.activePage;
  const activeLocked = !!active && locks(active.id, !!active.encrypted);
  const split = state.splitPage;
  const splitLocked = !!split && locks(split.id, !!split.encrypted);
  const encryption = state.activePageEncryption;
  const ofLocked = (pageId: string | undefined) =>
    pageId !== undefined &&
    ((activeLocked && active?.id === pageId) || (splitLocked && split?.id === pageId));
  const hasEncryptedText = activeLocked || splitLocked || showsEncryptedText(state);
  return {
    encryptionLockRevision: state.encryptionLockRevision + 1,
    vimMessage: null,
    ...(hasEncryptedText ? clearVimCommandPatch(state) : {}),
    // (These wait here only until the comments panel or a chat takes them, so whose text it is is
    // not kept. One that a chat took is the chat's.)
    ...(showsEncryptedText(state)
      ? { pendingCommentQuote: null, pendingCommentBlock: null, pendingAgentPrompt: null }
      : {}),
    ...(ofLocked(state.writingDialog?.pageId) ? { writingDialog: null } : {}),
    ...(ofLocked(state.pendingInlineEncrypt?.pageId) ? { pendingInlineEncrypt: null } : {}),
    ...(activeLocked && active
      ? {
          activePage: blankLockedPage(active),
          activePageOutline: [],
          activePageRichBlocks: null,
          activePageBacklinks: { linked: [], unlinked: [], outgoing: [], outgoingUnlinked: [] },
          activePageStats: null,
          activePageComments: null,
          activeHistoryRead: null,
          ...(state.pageQr?.pageId === active.id ? { pageQr: null } : {}),
        }
      : {}),
    ...(splitLocked && split ? { splitPage: blankLockedPage(split) } : {}),
    stackedPages: state.stackedPages.map((card) =>
      locks(card.id, !!card.encrypted) ? { ...card, content: '', tags: [] } : card,
    ),
    journalDays: state.journalDays.map((day) =>
      day.blocks.length > 0 && locks(day.pageId, !!day.encrypted) ? { ...day, blocks: [] } : day,
    ),
    ...(encryption && (spansLocked || activeLocked)
      ? { activePageEncryption: lockedEncryption(encryption, keyringCount) }
      : {}),
  };
}

/** Locking the vault or the whole keyring locks every encrypted note. */
function locksEveryEncryptedNote(_pageId: string, encrypted: boolean): boolean {
  return encrypted;
}

/**
 * Whether text of this note is a secret: the note is encrypted, or its encrypted passages are
 * unlocked now (a passage never unlocked shows nothing secret).
 */
export function noteIsSecret(state: AppState, pageId: string): boolean {
  if (state.lockStatus.locked) return false;
  const encryption = state.activePageEncryption;
  return (
    (state.activePage?.id === pageId && Boolean(state.activePage.encrypted)) ||
    (state.splitPage?.id === pageId && Boolean(state.splitPage.encrypted)) ||
    state.pagesMeta.some((e) => e.id === pageId && e.encrypted) ||
    Boolean(state.tree?.folders.some((f) => f.pages.some((p) => p.id === pageId && p.encrypted))) ||
    (state.activePageId === pageId &&
      encryption?.pageId === pageId &&
      (encryption.isUnlocked || encryption.inlineSpans.some((s) => s.decryptedText !== undefined)))
  );
}

/** Whether this window has the note open and unlocked, or its passages. */
export function secretIsOpen(state: AppState, pageId: string): boolean {
  return openSecretPages(state).has(pageId);
}

const CLOSED_DRAWING_BOARD = {
  drawingBoardOpen: false,
  drawingDraftId: null as string | null,
  activeDrawingPath: null as string | null,
  drawingInsertTargetPageId: null as string | null,
};

interface SuspendedDrawingBoard {
  vaultPath: string;
  draftId: string | null;
  activeDrawingPath: string | null;
  drawingInsertTargetPageId: string | null;
  /** What brings it back: the app's unlock, or that of the note it is drawn for. */
  until: 'app' | 'note';
}

/** The board a lock hid, opened again on its draft by the unlock. */
let suspendedDrawingBoard: SuspendedDrawingBoard | null = null;

function suspendDrawingBoard(state: AppState, until: SuspendedDrawingBoard['until']): void {
  suspendedDrawingBoard = {
    vaultPath: state.vaultPath,
    draftId: state.drawingDraftId,
    activeDrawingPath: state.activeDrawingPath,
    drawingInsertTargetPageId: state.drawingInsertTargetPageId,
    until,
  };
}

/** The work of draft `draftId` was saved to `path`: its board is on that file now, also one a lock
 * hid. */
export function moveDrawingBoard(draftId: string, path: string): void {
  if (suspendedDrawingBoard?.draftId === draftId) {
    suspendedDrawingBoard = { ...suspendedDrawingBoard, activeDrawingPath: path };
  }
  if (useAppStore.getState().drawingDraftId === draftId) {
    useAppStore.setState({ activeDrawingPath: path });
  }
}

function resumeDrawingBoard(get: () => AppState, until: SuspendedDrawingBoard['until']): void {
  const board = suspendedDrawingBoard;
  if (board?.until !== until) return;
  suspendedDrawingBoard = null;
  if (board.vaultPath !== get().vaultPath) return;
  get().openDrawingBoard({
    draftId: board.draftId,
    path: board.activeDrawingPath,
    insertIntoPageId: board.drawingInsertTargetPageId,
  });
}

/**
 * What a lock of encrypted notes makes of the work that holds a secret and is not in a note yet: a
 * comment being written, a drawing, a text that could not be saved. When the time was over it is
 * hidden until the note is unlocked (`hide`): the user did nothing, and was told nothing. A lock by
 * hand, and that of the app, drops it (`drop`). Only the one by hand drops the draft of a quick
 * capture as well (`captureDraft.ts`).
 */
type SecretDrafts = 'hide' | 'drop' | 'drop by hand';

/**
 * Keys were taken away — all of them, or one note's (`pageId`): the drafts holding such a secret
 * leave the screen, and so does the drawing board of such a note, saved or not.
 * `before`: the state in which the secret was open, when the lock is in `state` already.
 */
function lockSecretDrafts(
  drafts: SecretDrafts,
  state: AppState,
  pageId?: string,
  before: AppState = state,
): Partial<AppState> {
  const note = pageId === undefined ? undefined : { vaultPath: state.vaultPath, pageId };
  const taken =
    drafts === 'hide'
      ? hideSecretSessionDrafts(note)
      : forgetSecretSessionDrafts(note, { byHand: drafts === 'drop by hand' });
  const holdsSecret = (draftId: string | null, target: string | null) =>
    (draftId !== null && taken.has(draftId)) ||
    (target !== null &&
      (pageId === undefined
        ? noteIsSecret(state, target) || noteIsSecret(before, target)
        : target === pageId));
  const suspended = suspendedDrawingBoard;
  if (
    drafts !== 'hide' &&
    suspended &&
    ((suspended.until === 'note' && pageId === undefined) ||
      holdsSecret(suspended.draftId, suspended.drawingInsertTargetPageId))
  ) {
    suspendedDrawingBoard = null;
  }
  const closesBoard =
    state.drawingBoardOpen && holdsSecret(state.drawingDraftId, state.drawingInsertTargetPageId);
  if (closesBoard && drafts === 'hide') suspendDrawingBoard(state, 'note');
  return {
    ...(closesBoard ? CLOSED_DRAWING_BOARD : {}),
    ...(state.toasts.some((toast) => toast.secret)
      ? { toasts: state.toasts.map((toast) => lockedToast(toast, drafts, pageId)) }
      : {}),
  };
}

/** A message that hands over a text of a locked note cannot do so, and then says so. */
function lockedToast(toast: ToastItem, drafts: SecretDrafts, pageId?: string): ToastItem {
  const { secret, actionLabel: _, onAction: __, ...rest } = toast;
  if (!secret || (pageId !== undefined && secret.pageId !== pageId)) return toast;
  return drafts === 'hide' ? { ...rest, secret } : { ...rest, message: secret.goneMessage };
}

/** The note was unlocked: what its lock hid is there again (`lockSecretDrafts`). */
function showSecretDrafts(get: () => AppState, set: StoreSetter, pageId: string): void {
  showSecretSessionDrafts({ vaultPath: get().vaultPath, pageId });
  if (get().toasts.some((toast) => toast.secret?.pageId === pageId)) {
    set((state) => ({
      toasts: state.toasts.map((toast) =>
        toast.secret?.pageId === pageId
          ? { ...toast, actionLabel: toast.secret.actionLabel, onAction: toast.secret.onAction }
          : toast,
      ),
    }));
  }
  if (suspendedDrawingBoard?.drawingInsertTargetPageId === pageId && !get().drawingBoardOpen) {
    resumeDrawingBoard(get, 'note');
  }
}

/** The notes whose decrypted text the store holds: the open pages, and one with open passages. */
function openSecretPages(state: AppState): Set<string> {
  const open = new Set<string>();
  for (const page of [state.activePage, state.splitPage]) {
    if (page && isOpenEncryptedPage(page)) open.add(page.id);
  }
  const passages = state.activePageEncryption;
  if (passages?.inlineSpans.some((span) => span.decryptedText !== undefined)) {
    open.add(passages.pageId);
  }
  return open;
}

/** The app locks: the secrets go, and an open board without one is hidden until the unlock. */
function lockDrawingBoard(state: AppState): Partial<AppState> {
  const closed = lockSecretDrafts('drop', state);
  if (state.drawingBoardOpen && !('drawingBoardOpen' in closed)) suspendDrawingBoard(state, 'app');
  return { ...closed, ...CLOSED_DRAWING_BOARD };
}

/**
 * The order of the questions about the lock: how many were asked; up to which one an answer that
 * the app is open (`status`), or that keys are (`keys`), is too old to count; and up to which one
 * an answer "locked" (`unlocked`) or "no keys" (`opened`) is, as the user opened them since.
 */
const lockOrder = { asked: 0, status: 0, keys: 0, unlocked: 0, opened: 0 };

/** Numbers a question whose answer goes through `answeredLock`; called as the question is sent. */
function askLock(): number {
  lockOrder.asked += 1;
  return lockOrder.asked;
}

/** `read`, asked for with question `asked`, says locked of a note that was unlocked since then. */
function unlockedSince(shown: PageDetail | null, read: PageDetail, asked: number): boolean {
  return (
    shown?.id === read.id &&
    isOpenEncryptedPage(shown) &&
    isLockedEncryptedPage(read) &&
    asked < lockOrder.opened
  );
}

/** Up to which question the answers are from before a lock: of every encrypted note, and of one. */
const textLocks = { every: 0, notes: new Map<string, number>() };

/** Encrypted notes lock now: all, or the one with `pageId`. */
function textLocked(pageId?: string): void {
  if (pageId) textLocks.notes.set(pageId, lockOrder.asked);
  else textLocks.every = lockOrder.asked;
}

/** Whether `pageId`, or passages in it, locked after question `asked` was sent. */
function lockedSince(pageId: string, asked: number): boolean {
  return Math.max(textLocks.every, textLocks.notes.get(pageId) ?? 0) >= asked;
}

/**
 * `read`, asked for with question `asked`, as it may be shown: without its text when the note locked
 * while the answer was on its way, unless the user opened it again since.
 */
function withoutLockedText(state: AppState, read: PageDetail, asked: number): PageDetail {
  if (!isOpenEncryptedPage(read)) return read;
  const isOpenAgain = [state.activePage, state.splitPage].some(
    (shown) => shown?.id === read.id && isOpenEncryptedPage(shown),
  );
  const lockedByApp = state.lockStatus.locked;
  const lockedByKeyring = asked <= lockOrder.keys && state.lockStatus.keyringCount === 0;
  const isStale = lockedByApp || (!isOpenAgain && (lockedSince(read.id, asked) || lockedByKeyring));
  return isStale ? blankLockedPage(read) : read;
}

/** `encryption` of `pageId`, asked for with question `asked`: no passage that locked since is open. */
function passagesAsShown(
  encryption: EncryptionStatusResult | null,
  pageId: string,
  asked: number,
  state?: AppState,
): EncryptionStatusResult | null {
  if (encryption === null) return null;
  const lockedByApp = state?.lockStatus.locked === true;
  const lockedByKeyring =
    state !== undefined &&
    asked <= lockOrder.keys &&
    state.lockStatus.keyringCount === 0 &&
    asked >= lockOrder.opened;
  const isStale =
    lockedByApp ||
    lockedByKeyring ||
    (lockedSince(pageId, asked) && asked >= lockOrder.opened);
  return isStale ? lockedEncryption(encryption, 0) : encryption;
}

/** What the user did with question `asked` opened the app, or a note's key: see `lockOrder`. */
function openedLock(part: 'unlocked' | 'opened', asked: number): void {
  lockOrder[part] = Math.max(lockOrder[part], asked);
}

/**
 * The user opened an encrypted passage with question `asked`. It may be shown by the split pane
 * alone, so the time it stays open is asked for here (`useEncryptedNotesLock` goes on with it).
 */
function openedPassage(get: () => AppState, asked: number): void {
  openedLock('opened', asked);
  void get().askEncryptedNotesLock();
}

/**
 * `lockStatus` after the answer to question `asked`: a whole status, or the count of keys that the
 * encryption calls carry. The shell takes its calls in no fixed order, and an answer can arrive
 * long after it was given (with the slowest of the calls it was asked with). So a lock, or keys
 * that are gone, count whatever was answered before them, unless the user opened them since the
 * question; and from then on no answer still on its way can say that they are open. Any other
 * answer counts if none to a later question has. The state and the keys are ordered apart: a note
 * unlocked meanwhile does not void what the answer says of the app lock.
 */
function answeredLock(
  state: AppState,
  asked: number,
  answer: LockStatus | { keyringCount: number } | null,
): LockStatus {
  let next = state.lockStatus;
  if (!answer) return next;
  if (
    'locked' in answer &&
    asked > (answer.locked ? lockOrder.unlocked : lockOrder.status)
  ) {
    lockOrder.status = answer.locked ? lockOrder.asked : asked;
    next = { ...answer, keyringCount: next.keyringCount };
  }
  const noKeys = answer.keyringCount === 0;
  if (asked > (noKeys ? lockOrder.opened : lockOrder.keys)) {
    lockOrder.keys = noKeys ? lockOrder.asked : asked;
    next = { ...next, keyringCount: answer.keyringCount };
  }
  return next;
}

/** The answer to question `asked` about the app's lock, and what a lock takes off the screen. */
function shownLockStatus(state: AppState, asked: number, answer: LockStatus): Partial<AppState> {
  const lockStatus = answeredLock(state, asked, answer);
  const locking = lockStatus.locked && !state.lockStatus.locked;
  if (locking) {
    textLocked();
    extTimersGuard.invalidate();
  }
  const boardPatch = locking ? lockDrawingBoard(state) : null;
  const nextToasts = boardPatch
    ? clearExtensionNotifyToasts(boardPatch.toasts ?? state.toasts)
    : undefined;
  return {
    lockStatus,
    ...(locking
      ? {
          ...scrubLockedNotes(state, locksEveryEncryptedNote, true, 0),
          ...boardPatch,
          ...(nextToasts !== undefined ? { toasts: nextToasts } : {}),
          ...clearExtensionTimersPatch(state),
          ...clearVimCommandPatch(state),
          appLockModalOpen: false,
        }
      : {}),
  };
}

function sayCanvasNotOpened(get: () => AppState, canvasId: string, err: unknown): void {
  const { language, pushToast } = get();
  // (Behind the lock the unlock reads the notebook again.)
  if (normalizeRpcError(err).code === 'locked') return;
  pushToast({
    id: `canvas-not-opened-${canvasId}`,
    message: translate(language, 'canvasOpenFailedToast', {
      name: boardNameOf(canvasId),
      reason: canvasRefusal(language, err),
    }),
    tone: 'danger',
  });
}

/** What a note's window hears while its notebook is not open: all else is about the open one. */
const HEARD_WHILE_AWAY: ReadonlySet<ShellEvent['type']> = new Set(['lock.changed', 'theme.changed']);

/**
 * Whether the event is about what this window shows. Every window hears of every notebook, and a
 * page's id is a path in its own (docs/TAURI.md "Each window has its notebook"). Another notebook, or
 * none, has the quick capture and the tray's calendar start again; a note's window stays as it is
 * until its own is open again.
 */
function isAboutThisWindow(get: () => AppState, set: StoreSetter, event: ShellEvent): boolean {
  const { windowTie, vaultPath, notebookIsAway } = get();
  if (windowTie === 'leads') return true;
  if (event.type !== 'vault.changed') return !notebookIsAway || HEARD_WHILE_AWAY.has(event.type);
  const { reason } = event;
  if (windowTie === 'follows' && (reason === 'deleted' || reason === 'created')) {
    // (The quick capture keeps a draft for each notebook, also for one that is not open.)
    forgetNotebookSessionDrafts(event.vaultPath);
  }
  if ((reason === 'deleted' || reason === 'removed') && event.vaultPath === get().previousVaultPath) {
    // (The user comes back to another one from the documentation.)
    set({ previousVaultPath: null });
  }
  const isOwn = event.vaultPath === vaultPath;
  // (One made anew in the folder of a deleted one is another one.)
  const isAnother = reason === 'created' || (reason === 'opened' && !isOwn);
  if (isAnother || (isOwn && ['closed', 'deleted', 'removed'].includes(reason))) {
    if (windowTie === 'stays') set({ notebookIsAway: true });
    else startAgainWith(isAnother ? event.vaultPath : '', get, set);
    return false;
  }
  if (notebookIsAway && isOwn && reason === 'opened') {
    void goOnInNotebook(get, set);
    return false;
  }
  return isOwn && !notebookIsAway;
}

/** The notebook at `vaultPath` (`''`: none) is the open one, in a window that follows it. */
function startAgainWith(vaultPath: string, get: () => AppState, set: StoreSetter): void {
  set({ ...createVaultScopedResetState(vaultPath), vaultPath, ready: false });
  // (A start without a notebook would open the default one.)
  if (vaultPath) void get().bootstrap();
}

/** The notebook of this note's window is open again: what waited here is saved, the note read. */
async function goOnInNotebook(get: () => AppState, set: StoreSetter): Promise<void> {
  set({ notebookIsAway: false, keptTextIsLetGo: false });
  keepQuitDraftsAgain();
  keepDraftsAgain();
  // (Who was asked whether the window may go without its text stays: it can be saved again.)
  useUnsavedSources.getState().answer(false);
  await settleWithin(saveOpenFields(), 3000);
  try {
    await get().refreshCoreData();
  } catch (err) {
    const reason = normalizeRpcError(err).message;
    void diagLogEvent('app', 'warning', `a note's window was not read again: ${reason}`);
  }
}

/**
 * Asks the shell whether the app is locked, and shows it. A window that opens with the answer
 * catches up with what the lock kept from it — once, whoever unlocked the app and however many
 * answers say so.
 */
async function readAppLock(get: () => AppState, set: StoreSetter): Promise<void> {
  const { client } = get();
  if (!client) return;
  const asked = askLock();
  const status = await client.call('lock.status', {}).catch(() => null);
  if (!status || get().client !== client) return;
  const wasLocked = get().lockStatus.locked;
  set((state) => shownLockStatus(state, asked, status));
  if (!wasLocked || get().lockStatus.locked) return;
  resumeDrawingBoard(get, 'app');
  // Locked since the start: nothing of the notebook has been loaded yet (`bootstrap`).
  if (!get().ready) {
    void get().bootstrap();
    return;
  }
  if (get().notebookIsAway) return;
  // What was typed here and not saved when another window locked the app was refused since.
  flushActiveEdits();
  // The page shows the notebook as it was when the app was locked.
  readNotebookAgain(get, 'the unlock');
  followHabits(get);
  followBoard(get);
  void followConflicts(get);
  if (listsBehindLock === get().vaultPath) {
    set((state) => ({ openedBehindLock: state.openedBehindLock + 1 }));
    readListsBehindLock(client, get, set).catch((err: unknown) => {
      const reason = normalizeRpcError(err).message;
      void diagLogEvent('app', 'warning', `the lists were not read after the unlock: ${reason}`);
    });
  } else if (refusedByLock.size > 0) {
    // (Both swallow a refusal and note it again.)
    const again = [...refusedByLock];
    refusedByLock.clear();
    for (const list of again) void get()[list]();
  }
}

/** `refreshCoreData` after something that is done, for a caller that does not wait for it. */
function readNotebookAgain(get: () => AppState, after: string): void {
  get()
    .refreshCoreData()
    .catch((err: unknown) => notebookNotRead(after, err));
}

function notebookNotRead(after: string, err: unknown): void {
  const reason = normalizeRpcError(err).message;
  void diagLogEvent('app', 'warning', `the notebook was not read after ${after}: ${reason}`);
}

/**
 * The checks of the habits stand in the notes: the Habits view that is open reads them again with
 * the notebook. (Opening the view reads them, too.)
 */
function followHabits(get: () => AppState): void {
  if (get().activeDestination === 'habits') void get().loadHabits();
}

/**
 * `lock.changed`: the app was locked or unlocked, here or in another window. A lock is on the
 * screen at once. The rest — the hint, the wait after wrong PINs, and that the app is open — is
 * what the shell says when it is asked: two events may come in the other order.
 */
function followAppLock(get: () => AppState, set: StoreSetter, locked: boolean): void {
  const asked = askLock();
  if (locked) {
    cancelPendingDerivedRefresh(true);
    clearExtMacroCache();
    textLocked();
    set((state) =>
      shownLockStatus(state, asked, { ...state.lockStatus, locked: true, keyringCount: 0 }),
    );
  } else {
    openedLock('unlocked', asked);
    lastLockActivityAt = Date.now();
  }
  void readAppLock(get, set);
}

/**
 * What is typed and not saved yet goes to the shell before its notes lock (`pageId`: this one
 * alone). A window that shows none of their text has nothing to save for them: an unfinished text
 * of another note is left as it is.
 */
function flushEditsOfLockedNotes(pageId?: string): Promise<void> {
  return encryptedTextOnScreen(pageId) ? flushActiveEditsBeforeLock() : Promise.resolve();
}

/**
 * Encrypted notes were locked — all of them, or one (`pageId`): takes their text out of the window
 * at once and reads the locked pages back afterwards. A page that cannot be read stays blank rather
 * than keeping what it showed while unlocked. `keys`: the answer (to question `asked`) that says how
 * many keys are left.
 */
async function showNotesLocked(
  get: () => AppState,
  set: StoreSetter,
  asked: number,
  keys: { keyringCount: number } | null,
  drafts: SecretDrafts,
  pageId?: string,
): Promise<void> {
  const before = get();
  const { client, activePageId: activeId } = before;
  const locks = pageId
    ? (id: string, encrypted: boolean) => encrypted && id === pageId
    : locksEveryEncryptedNote;
  const spansLocked = !pageId || pageId === activeId;
  const lockedId = (page: PageDetail | null) =>
    page && locks(page.id, !!page.encrypted) ? page.id : null;
  const activeReadId = lockedId(before.activePage);
  const splitReadId = lockedId(before.splitPage);
  if (!pageId) encryptedTextUsedAt = null;
  cancelPendingDerivedRefresh(true);
  textLocked(pageId);
  set((state) => {
    const lockStatus = answeredLock(state, asked, keys);
    return {
      ...scrubLockedNotes(state, locks, spansLocked, lockStatus.keyringCount),
      ...lockSecretDrafts(drafts, state, pageId),
      lockStatus,
    };
  });
  if (!client || (!activeReadId && !splitReadId && !(spansLocked && activeId))) return;
  const statusAsked = askLock();
  const [page, encStatus, splitPage] = await Promise.all([
    activeReadId
      ? client.call('page.read', { pageId: activeReadId }).catch(() => null)
      : Promise.resolve(null),
    spansLocked && activeId
      ? client.call('encryption.status', { pageId: activeId }).catch(() => null)
      : Promise.resolve(null),
    splitReadId
      ? client.call('page.read', { pageId: splitReadId }).catch(() => null)
      : Promise.resolve(null),
  ]);
  // (A note, or its passages, that the user opened again since then stay open.)
  const readsBack = (shown: PageDetail | null, read: PageDetail | null) =>
    read !== null && shown?.id === read.id && !unlockedSince(shown, read, statusAsked);
  const statusCounts = encStatus && statusAsked >= lockOrder.opened;
  // (Another lock may have come since: what it took off the screen stays off.)
  set((state) => ({
    ...(page && readsBack(state.activePage, page)
      ? { activePage: withoutLockedText(state, page, statusAsked) }
      : {}),
    ...(statusCounts && state.activePageId === activeId
      ? { activePageEncryption: passagesAsShown(encStatus, activeId ?? '', statusAsked) }
      : {}),
    ...(splitPage && readsBack(state.splitPage, splitPage)
      ? { splitPage: withoutLockedText(state, splitPage, statusAsked) }
      : {}),
    lockStatus: answeredLock(state, statusAsked, encStatus),
  }));
}

/** Shows a note that was just encrypted, or decrypted for good, and the keys that are open now. */
async function showConvertedNote(
  client: BrulionClient,
  res: EncryptionNoteTransformResult,
  get: () => AppState,
  set: StoreSetter,
): Promise<void> {
  const { page } = res;
  if (!res.ok || !page) return;
  const asked = askLock();
  const [encStatus, status] = await Promise.all([
    client.call('encryption.status', { pageId: res.pageId }).catch(() => null),
    client.call('lock.status', {}).catch(() => null),
  ]);
  set((state) => ({
    activePageId: res.pageId,
    activePage: page,
    activePageEncryption: encStatus,
    lockStatus: answeredLock(state, asked, status),
  }));
  await get().refreshCoreData();
}

/** What a notebook takes with it when the one at `nextVaultPath` (`''`: none) opens. */
function createVaultScopedResetState(nextVaultPath: string) {
  // The lists below are emptied: an answer still on its way is for the notebook that is left.
  macrosGuard.invalidate();
  extensionsGuard.invalidate();
  contributionsGuard.invalidate();
  luauFollowed = { key: '', ran: false };
  suspendedDrawingBoard = null;
  // The shell forgets every key when another notebook opens or this one closes, not when the same
  // one is opened again (`same_vault_refresh`). What held a secret goes with the keys, and an
  // answer about the lock asked for before is about the notebook that is left.
  const { vaultPath, lockStatus, toasts, activeCanvas, activeTimers, primaryTimerId } =
    useAppStore.getState();
  const keysGone = nextVaultPath !== vaultPath;
  if (keysGone) {
    forgetSecretSessionDrafts();
    extTimersGuard.invalidate();
    const { asked } = lockOrder;
    Object.assign(lockOrder, { status: asked, keys: asked, unlocked: asked, opened: asked });
  }
  conflictsGuard.invalidate();
  canvasLoadGuard.invalidate();
  return {
    ...CLOSED_DRAWING_BOARD,
    lockStatus: keysGone
      ? { ...lockStatus, keyringCount: 0, fileProblem: undefined }
      : lockStatus,
    toasts: keysGone
      ? clearExtensionNotifyToasts(toasts.map((toast) => lockedToast(toast, 'drop')))
      : toasts,
    ...(keysGone ? clearExtensionTimersPatch({ activeTimers, primaryTimerId }) : {}),
    activePageId: null as string | null,
    activeFilePath: null as string | null,
    attachmentOpenRequest: null as { path: string; seq: number } | null,
    activeUrl: null as string | null,
    activePage: null as PageDetail | null,
    activePageBacklinks: {
      linked: [] as BacklinkItem[],
      unlinked: [] as BacklinkItem[],
      outgoing: [] as BacklinkItem[],
      outgoingUnlinked: [] as BacklinkItem[],
    } as PageBacklinksResult,
    activePageOutline: [] as OutlineHeading[],
    activePageRichBlocks: null as PageRichBlocksResult | null,
    activePageEncryption: null as EncryptionStatusResult | null,
    activePageStats: null as PageStatsDto | null,
    activePageComments: null as CommentListResult | null,
    pendingJumpLine: null as { pageId: string; line: number } | null,
    splitPageId: null as string | null,
    splitPage: null as PageDetail | null,
    stackedPages: [] as StackedSidebarPage[],
    activeThreadId: null as string | null,
    // (A chat written there before is in the pane again, not the notebook's latest thread.)
    chatPaneThreadId: writtenPaneChat(nextVaultPath),
    activeProjectFilter: null as string | null,
    activeTag: null as string | null,
    navigationOrigin: null as { title: string; target: NavigateTarget } | null,
    arrivedFromPage: null as { id: string; title: string } | null,
    historyBack: [] as NavigateTarget[],
    historyForward: [] as NavigateTarget[],
    tabs: [] as TabItem[],
    activeTabId: '',
    tree: null as TreeListResult | null,
    journalDays: [] as JournalDay[],
    journalReadOn: '',
    journalDayContext: null as JournalDayContextResult | null,
    pagesMeta: [] as PageMetaEntry[],
    savedSearches: [] as SavedSearchDto[],
    totalDaysWithNotes: 0,
    todaySummary: null as TodaySummary | null,
    upcomingReminder: null as UpcomingReminder | null,
    taskFilter: 'all' as TaskFilter,
    taskListParams: { filter: 'all' } as TasksListParams,
    taskSections: [] as TaskSection[],
    taskCounts: DEFAULT_TASK_COUNTS,
    taskAvailableTags: [] as string[],
    taskAvailablePages: [] as TaskPageOption[],
    taskQueryText: 'type:tasks status:open',
    savedTaskQueries: [] as SavedTaskQuery[],
    calendarItems: [] as CalendarItem[],
    calendarRange: null as { start: string; end: string; view: CalendarViewMode } | null,
    searchQuery: '',
    searchResults: [] as SearchResult[],
    searchAttachmentsPending: 0,
    searchExplain: null as string | null,
    searchError: null as string | null,
    tags: [] as TagEntry[],
    graph: { nodes: [], edges: [] } as GraphDataResult,
    syncStatus: DEFAULT_SYNC_STATUS,
    syncRecoveryKey: null as string | null,
    syncProgress: null as SyncProgressDto | null,
    syncPendingDeletions: [] as SyncDeletionItemDto[],
    syncDeletionGuardOpen: false,
    syncHistory: [] as SyncHistoryRunDto[],
    agentThreads: [] as AgentThread[],
    waitingAgentsCount: 0,
    runningAgentsCount: 0,
    extensions: [] as ExtensionSummary[],
    extensionOverlay: null as ExtensionAppOverlayDto | null,
    extensionContributions: [] as ExtensionContributionDto[],
    backupsInfo: null as BackupsListResult | null,
    ioExportPlan: null as IoExportPlanResult | null,
    flashcards: [] as FlashcardItem[],
    flashcardsDecks: [] as FlashcardDeckSummary[],
    flashcardsDueCount: 0,
    flashcardsReviewedToday: 0,
    flashcardsUndoSteps: [] as unknown[][],
    flashcardsStats: null as FlashcardsStatsResult | null,
    flashcardsSettings: null as FlashcardsSettingsDto | null,
    habits: [] as HabitEntry[],
    habitsFileProblem: null as string | null,
    // Its macros are those of the notebook that is left, and so would be what it saves.
    macroDialog: null as AppState['macroDialog'],
    gymSummary: null as GymSummaryResult | null,
    gymUnit: 'kg' as GymUnit,
    // (The same notebook opened again keeps its board: it is read again, `followBoard`.)
    activeCanvas: keysGone ? null : activeCanvas,
    canvasRequestedId: null as string | null,
    activeBasePath: null as string | null,
    conflicts: [] as ConflictEntry[],
    attachments: [] as AttachmentItem[],
    attachmentsTotalBytes: 0,
    attachmentsKind: 'all' as AttachmentFilterKind,
    attachmentsQuery: '',
    attachmentsHydrated: false,
    notifications: [] as NotificationItem[],
    notificationsUnreadCount: 0,
    trashItems: [] as TrashItemDto[],
    pageHistory: [] as HistoryEntryDto[],
    activeHistoryRead: null as HistoryReadResult | null,
    cleanupScan: null as CleanupScanResult | null,
    periodicNotes: null as PeriodicListResult | null,
    templates: [] as TemplateEntryDto[],
    vaultStats: null as VaultStatsDto | null,
    pageQr: null as PageQrResult | null,
    themePages: [] as ThemePageDto[],
    activeThemePath: null as string | null,
    drawingsList: [] as DrawingSummaryDto[],
    pendingCommentQuote: null as string | null,
    pendingCommentBlock: null as PendingCommentBlock | null,
    commentsBlockFilter: null as CommentsBlockFilter | null,
    pendingAgentPrompt: null as string | null,
    pendingInlineEncrypt: null as { pageId: string; text: string } | null,
    folderModal: null as FolderModalState,
    writingDialog: null as AppState['writingDialog'],
    userMacros: [] as UserMacroEntry[],
    // Its matches and its question are those of the notebook that is left.
    globalReplaceOpen: false,
    macrosFileProblem: null as string | null,
  };
}

/** Counts the ticks answered: a summary asked for before one may not have it. */
let habitTicks = 0;

/** The state after a `habits.summary`. */
function habitsPatch(
  res: RpcResult<'habits.summary'>,
): Pick<AppState, 'habits' | 'habitsToday' | 'habitsFileProblem'> {
  return {
    habits: res.habits,
    habitsToday: res.today,
    habitsFileProblem: res.fileProblem ?? null,
  };
}

/**
 * The second phase of `bootstrap()`: the data of every view but the first one, asked for after
 * the store is `ready` and applied as each answer arrives. An answer is dropped when a newer
 * `bootstrap()` (or `dispose`) came since, when another notebook was opened, or when the view's
 * own loader has fetched the same data after this phase started (a navigation to Tasks, the
 * Calendar or Attachments never has its newer answer overwritten by this older one).
 */
async function hydrateBootstrapData(args: {
  client: BrulionClient;
  get: () => AppState;
  set: StoreSetter;
  bootstrap: LatestTicket;
  vaultPath: string;
  todayIso: string;
  dayTicket: LatestTicket;
  extensionsKnown: boolean;
  pageStarts: boolean;
  hasAiConfigStore: boolean;
}): Promise<void> {
  const {
    client,
    get,
    set,
    bootstrap,
    vaultPath,
    todayIso,
    dayTicket,
    extensionsKnown,
    pageStarts,
    hasAiConfigStore,
  } = args;
  const current = () =>
    bootstrap.isCurrent() &&
    get().client === client &&
    get().vaultPath === vaultPath;
  // Applies one answer; a call that failed leaves the default the first phase set.
  const settle = async <T>(call: Promise<T>, apply: (value: T) => void): Promise<void> => {
    let value: T;
    try {
      value = await call;
    } catch {
      return;
    }
    if (current()) apply(value);
  };

  // A board that was open before this start is read again.
  followBoard(get);
  const tasksTicket = tasksLoadGuard.watch();
  const attachmentsTicket = attachmentsLoadGuard.watch();
  const calendarTicket = calendarLoadGuard.watch();
  const conflictsTicket = conflictsGuard.watch();
  const agentsTicket = agentsListOrder.begin();
  const initialCalRange = currentMonthRange();

  // In the order the views are likely to be wanted: the shell answers one call at a time.
  const jobs: Array<Promise<void>> = [];
  if (hasAiConfigStore) {
    jobs.push(get().loadAiConfig().catch(() => {}));
  }
  // First: the journal and pages shown now wait on it to place their pictures (a bare
  // `![[photo.png]]` lives in `assets/`, the browser's pictures are its `previewUrl`s). Settled
  // either way, so a file that is really missing shows its error after it.
  jobs.push(
    client.call('attachments.list', { kind: 'all' }).then(
      (res) => {
        if (!current() || !attachmentsTicket.isCurrent()) return;
        set({
          attachments: res.items,
          attachmentsTotalBytes: res.totalBytes,
          attachmentsHydrated: true,
        });
      },
      () => {
        if (!current() || !attachmentsTicket.isCurrent()) return;
        set({ attachmentsHydrated: true });
      },
    ),
  );
  if (!extensionsKnown) {
    jobs.push(
      settle(client.call('extensions.list', {}), (res) => {
        set({ extensions: res.extensions, extensionOverlay: res.overlay ?? null });
      }).then(async () => {
        if (!current()) return;
        // The disabled ones are known now: a tab or the view shown that belongs to one goes.
        const loaded = get();
        if (
          loaded.tabs.some((tab) => !targetIsEnabled(loaded, tab.target)) ||
          !targetIsEnabled(loaded, currentTargetFromState(loaded))
        ) {
          await reconcileDisabledExtensionState(client, get, set, {
            alignActiveView: pageStarts,
          }).catch(() => {});
        }
      }),
    );
  }
  jobs.push(
    settle(client.call('commands.list', {}), (res) => {
      set({ commands: res.commands, recentCommandIds: res.recentIds });
    }),
    settle(client.call('tasks.list', { filter: 'all' }), (res) => {
      if (!tasksTicket.isCurrent()) return;
      set({ taskSections: res.sections, taskCounts: res.counts });
    }),
    settle(client.call('sync.status', {}), (res) =>
      set({ syncStatus: normalizeSyncStatus(res) }),
    ),
    settle(client.call('agents.list', {}), (res) => {
      if (!agentsTicket.take()) return;
      set((state) => ({
        agentThreads: res.threads,
        agentDevices: res.devices,
        waitingAgentsCount: res.waitingCount,
        runningAgentsCount: res.runningCount,
        activeThreadId: state.activeThreadId ?? res.threads[0]?.id ?? null,
      }));
      freeTextOfGoneThreads(get);
    }),
    settle(client.call('tags.list', {}), (res) => set({ tags: res.tags })),
    settle(client.call('projects.list', {}), (res) => set({ projects: res.projects })),
    settle(client.call('notifications.list', {}), (res) => {
      set({ notifications: res.items, notificationsUnreadCount: res.unreadCount });
    }),
    settle(client.call('spell.getConfig', {}), (res) => {
      set({
        spellEnabled: res.enabled,
        spellAvailable: res.available,
        spellDictionaries: res.dictionaries,
        spellLanguages: res.languages,
        spellDictionary: res.dictionaryWords,
      });
    }),
    settle(
      (async () => {
        const first = await client.call('calendar.range', {
          start: initialCalRange.start,
          end: initialCalRange.end,
          view: 'month',
        });
        const todayRange =
          first.today && (first.today < initialCalRange.start || first.today > initialCalRange.end)
            ? monthRangeForIsoDate(first.today)
            : null;
        if (!todayRange) return { res: first, range: initialCalRange };
        const res = await client.call('calendar.range', {
          start: todayRange.start,
          end: todayRange.end,
          view: 'month',
        });
        return { res, range: todayRange };
      })(),
      ({ res, range }) => {
        set((state) => ({
          calendarToday: res.today,
          ...(dayTicket.isCurrent() ? { selectedCalendarDate: res.today } : {}),
          ...(state.habitsToday === todayIso ? { habitsToday: res.today } : {}),
          ...(calendarTicket.isCurrent()
            ? {
                calendarItems: res.items,
                calendarRange: { start: range.start, end: range.end, view: 'month' as const },
              }
            : {}),
        }));
      },
    ),
    settle(client.call('habits.summary', {}), (res) => {
      set(habitsPatch(res));
    }),
    settle(client.call('flashcards.due', {}), (res) => {
      set({
        flashcards: res.cards,
        flashcardsDecks: res.decks ?? [],
        flashcardsDueCount: res.dueCount,
        flashcardsReviewedToday: res.reviewedToday,
      });
    }),
    settle(client.call('conflicts.list', {}), (res) => {
      if (conflictsTicket.isCurrent()) set({ conflicts: res.conflicts });
    }),
    settle(readCanvas(client, 'canvas-main'), (res) => {
      // (A board may be open by now, or be asked for: by the restored tab, or by `CanvasView`.)
      const { activeCanvas, canvasRequestedId } = get();
      if (!activeCanvas && canvasRequestedId === null) set({ activeCanvas: res });
    }),
    settle(client.call('backups.list', {}), (res) => set({ backupsInfo: res })),
    settle(client.call('io.formats', {}), (res) => set({ ioFormats: res })),
    settle(client.call('periodic.list', {}), (res) => set({ periodicNotes: res })),
    settle(client.call('templates.list', {}), (res) => set({ templates: res.templates })),
    settle(client.call('hotkeys.list', {}), (res) => set({ hotkeys: res.bindings })),
    // The heaviest answer, and a view of its own: last.
    settle(client.call('graph.data', {}), (res) => set({ graph: res })),
  );
  await Promise.all(jobs);
}

/**
 * The notebook that was opened while the app was locked, as one with a PIN is: the shell refused its
 * lists, which the core data does not have (templates, attachments, flashcards, extensions …). They
 * are read after the unlock.
 */
let listsBehindLock: string | null = null;
/** That notebook is to show its journal, which a locked shell does not open. */
let isJournalBehindLock = false;
/** The lists of an open notebook that a lock kept from the store: they are read after the unlock. */
const refusedByLock = new Set<'loadUserMacros' | 'loadExtensionContributions'>();

/** The first look at a notebook that was opened. `false`: it is locked, and read after the unlock. */
async function readOpenedNotebook(
  client: BrulionClient,
  get: () => AppState,
  set: StoreSetter,
  dayTicket: LatestTicket,
): Promise<boolean> {
  const { vaultPath } = get();
  listsBehindLock = vaultPath;
  isJournalBehindLock = false;
  try {
    await get().refreshCoreData();
  } catch (err) {
    if (normalizeRpcError(err).code !== 'locked') {
      // (No lock refused it: a later one is an ordinary lock, whose unlock makes nothing anew.)
      listsBehindLock = null;
      throw err;
    }
    return false;
  }
  await reloadVaultSecondaryData(client, vaultPath, get, set, dayTicket);
  return listsBehindLock !== vaultPath;
}

async function readListsBehindLock(
  client: BrulionClient,
  get: () => AppState,
  set: StoreSetter,
): Promise<void> {
  // (A page of the notebook before it is no page of this one. First of all: later the user may have
  // opened something else.)
  if (isJournalBehindLock || (get().activeDestination === 'page' && !get().activePageId)) {
    await get().navigate({ destination: 'journal' });
    isJournalBehindLock = false;
  }
  // (`AppShell` asked for these two when the notebook changed, and was refused as well. Before the
  // rest, so a lock that comes meanwhile is met by the lists below too, and all is read after the
  // unlock.)
  await Promise.all([get().loadUserMacros(), get().loadExtensionContributions()]);
  if (listsBehindLock !== get().vaultPath || get().lockStatus.locked) return;
  await reloadVaultSecondaryData(client, get().vaultPath, get, set, calendarPickGuard.begin());
}

async function reloadVaultSecondaryData(
  client: BrulionClient,
  expectedVaultPath: string,
  get: () => AppState,
  set: (
    partial:
      | AppState
      | Partial<AppState>
      | ((state: AppState) => AppState | Partial<AppState>),
  ) => void,
  dayTicket: LatestTicket,
): Promise<void> {
  const lockAsked = askLock();
  let isRefused = false;
  const unread = (err: unknown) => {
    const { code, message } = normalizeRpcError(err);
    if (code === 'locked') isRefused = true;
    else void diagLogEvent('app', 'warning', `a list of the opened notebook was not read: ${message}`);
    return null;
  };
  const conflictsTicket = conflictsGuard.begin();
  const agentsTicket = agentsListOrder.begin();
  const [
    cmdList,
    habitsRes,
    flashcardsRes,
    agentsRes,
    syncRes,
    conflictsRes,
    extensionsRes,
    backupsRes,
    attachmentsRes,
    lockRes,
    periodicRes,
    templatesRes,
  ] = await Promise.all([
    client.call('commands.list', {}).catch(unread),
    client.call('habits.summary', {}).catch(unread),
    client.call('flashcards.due', {}).catch(unread),
    client.call('agents.list', {}).catch(unread),
    client.call('sync.status', {}).catch(unread),
    client.call('conflicts.list', {}).catch(unread),
    client.call('extensions.list', {}).catch(unread),
    client.call('backups.list', {}).catch(unread),
    client.call('attachments.list', { kind: 'all' }).catch(unread),
    client.call('lock.status', {}).catch(() => null),
    client.call('periodic.list', {}).catch(unread),
    client.call('templates.list', {}).catch(unread),
    // (Set at once: a card put on the empty board before the last answer would be covered by it.
    // `CanvasView` may have opened a board of this notebook by now, or be reading one.)
    readCanvas(client, 'canvas-main').then((canvas) => {
      const { vaultPath, lockStatus, activeCanvas, canvasRequestedId } = get();
      if (vaultPath !== expectedVaultPath || lockStatus.locked) return;
      if (!activeCanvas && canvasRequestedId === null) set({ activeCanvas: canvas });
    }, unread),
  ]);
  if (get().vaultPath !== expectedVaultPath) return;
  // Nothing of the notebook is put behind a lock that came meanwhile: the unlock reads it again.
  const lockStatus = answeredLock(get(), lockAsked, lockRes);
  if (lockStatus.locked) {
    set({ lockStatus });
    return;
  }
  if (!isRefused && listsBehindLock === expectedVaultPath) listsBehindLock = null;
  set((state) => ({
    ...(cmdList ? { commands: cmdList.commands, recentCommandIds: cmdList.recentIds } : {}),
    ...(habitsRes ? habitsPatch(habitsRes) : {}),
    ...(flashcardsRes
      ? {
          flashcards: flashcardsRes.cards,
          flashcardsDecks: flashcardsRes.decks ?? [],
          flashcardsDueCount: flashcardsRes.dueCount,
          flashcardsReviewedToday: flashcardsRes.reviewedToday,
        }
      : {}),
    ...(agentsRes && agentsTicket.take()
      ? {
          agentThreads: agentsRes.threads,
          agentDevices: agentsRes.devices,
          waitingAgentsCount: agentsRes.waitingCount,
          runningAgentsCount: agentsRes.runningCount,
          activeThreadId: agentsRes.threads[0]?.id ?? null,
        }
      : {}),
    ...(syncRes
      ? {
          syncStatus: normalizeSyncStatus(
            syncRes,
            conflictsRes && conflictsRes.conflicts.length === 0 ? 0 : undefined,
          ),
        }
      : {}),
    ...(conflictsRes && conflictsTicket.isCurrent() ? { conflicts: conflictsRes.conflicts } : {}),
    ...(extensionsRes
      ? {
          extensions: extensionsRes.extensions,
          extensionOverlay: extensionsRes.overlay ?? null,
        }
      : {}),
    ...(backupsRes ? { backupsInfo: backupsRes } : {}),
    ...(attachmentsRes
      ? {
          attachments: attachmentsRes.items,
          attachmentsTotalBytes: attachmentsRes.totalBytes,
        }
      : {}),
    attachmentsHydrated: true,
    lockStatus,
    ...(periodicRes ? { periodicNotes: periodicRes } : {}),
    ...(templatesRes ? { templates: templatesRes.templates } : {}),
    ...(dayTicket.isCurrent()
      ? { selectedCalendarDate: state.calendarToday || state.selectedCalendarDate }
      : {}),
  }));
  if (agentsRes) freeTextOfGoneThreads(get);
  if (extensionsRes) {
    const afterVaultReload = get();
    if (
      afterVaultReload.tabs.some((tab) => !targetIsEnabled(afterVaultReload, tab.target)) ||
      !targetIsEnabled(afterVaultReload, currentTargetFromState(afterVaultReload))
    ) {
      await reconcileDisabledExtensionState(client, get, set);
    }
  }
}

/**
 * `AppShell` loads the macros and the extensions' interface items when the notebook's folder
 * changes. The same folder opened again empties both lists and changes nothing it looks at.
 * The board stays open there, and may have been written meanwhile.
 */
function reloadListsOfReopenedVault(prevVaultPath: string, get: () => AppState): void {
  if (get().vaultPath !== prevVaultPath) return;
  void get().loadUserMacros();
  void get().loadExtensionContributions();
  followBoard(get);
}

async function refreshLocalizedData(
  client: BrulionClient,
  get: () => AppState,
  set: (
    partial:
      | AppState
      | Partial<AppState>
      | ((state: AppState) => AppState | Partial<AppState>),
  ) => void,
): Promise<void> {
  const {
    vaultPath: expectedVaultPath,
    taskFilter,
    taskListParams,
    calendarRange,
    calendarToday,
    journalDays,
    todaySummary,
    activePageId,
  } = get();

  const hasVault = expectedVaultPath.length > 0;
  const effectiveTaskParams: TasksListParams = {
    ...taskListParams,
    filter: taskFilter,
  };
  const currentTodayIso = journalDays.find((d) => d.isToday)?.date ?? todaySummary?.date;
  const fallbackRange =
    (currentTodayIso ? monthRangeForIsoDate(currentTodayIso) : null) ??
    monthRangeForIsoDate(calendarToday) ??
    currentMonthRange();
  const calQuery = calendarRange ?? {
    start: fallbackRange.start,
    end: fallbackRange.end,
    view: 'month' as CalendarViewMode,
  };

  const journalReadOn = localTodayIso();
  const [
    tabsRes,
    syncRes,
    notificationsRes,
    extensionsRes,
    extensionContributionsRes,
    ioFormatsRes,
    treeRes,
    journalRes,
    tasksRes,
    calRes,
    dayCtxRes,
    pagesMetaRes,
    periodicRes,
    habitsRes,
    flashcardsRes,
    gymRes,
    templatesRes,
  ] = await Promise.all([
    client.call('tabs.state', {}).catch(() => null),
    client.call('sync.status', {}).catch(() => null),
    client.call('notifications.list', {}).catch(() => null),
    client.call('extensions.list', {}).catch(() => null),
    client.call('extensions.contributions', {}).catch(() => null),
    client.call('io.formats', {}).catch(() => null),
    hasVault ? client.call('tree.list', {}).catch(() => null) : Promise.resolve(null),
    hasVault ? client.call('journal.list', {}).catch(() => null) : Promise.resolve(null),
    hasVault
      ? client.call('tasks.list', effectiveTaskParams).catch(() => null)
      : Promise.resolve(null),
    hasVault
      ? client
          .call('calendar.range', {
            start: calQuery.start,
            end: calQuery.end,
            view: calQuery.view,
          })
          .catch(() => null)
      : Promise.resolve(null),
    hasVault
      ? client
          .call('journal.dayContext', currentTodayIso ? { date: currentTodayIso } : {})
          .catch(() => null)
      : Promise.resolve(null),
    hasVault ? client.call('pages.listMeta', {}).catch(() => null) : Promise.resolve(null),
    hasVault ? client.call('periodic.list', {}).catch(() => null) : Promise.resolve(null),
    hasVault ? client.call('habits.summary', {}).catch(() => null) : Promise.resolve(null),
    hasVault ? client.call('flashcards.due', {}).catch(() => null) : Promise.resolve(null),
    hasVault ? client.call('gym.summary', {}).catch(() => null) : Promise.resolve(null),
    hasVault ? client.call('templates.list', {}).catch(() => null) : Promise.resolve(null),
  ]);

  if (get().vaultPath !== expectedVaultPath) return;

  set((state) => ({
    ...(tabsRes ? { tabs: tabsRes.tabs, activeTabId: tabsRes.activeTabId } : {}),
    ...(syncRes ? { syncStatus: normalizeSyncStatus(syncRes) } : {}),
    ...(notificationsRes
      ? {
          notifications: notificationsRes.items,
          notificationsUnreadCount: notificationsRes.unreadCount,
        }
      : {}),
    ...(extensionsRes
      ? {
          extensions: extensionsRes.extensions,
          extensionOverlay: extensionsRes.overlay ?? null,
        }
      : {}),
    ...(extensionContributionsRes
      ? { extensionContributions: extensionContributionsRes.items }
      : {}),
    ...(ioFormatsRes ? { ioFormats: ioFormatsRes } : {}),
    ...(treeRes ? { tree: treeRes } : {}),
    ...(journalRes
      ? {
          journalDays: journalRes.days,
          journalReadOn,
          totalDaysWithNotes: journalRes.totalDaysWithNotes,
          todaySummary: journalRes.todaySummary,
          upcomingReminder: normalizeUpcomingReminderCountdown(journalRes.todaySummary.nextAlarm),
        }
      : {}),
    ...(tasksRes
      ? {
          taskSections: tasksRes.sections,
          taskCounts: tasksRes.counts,
          taskAvailableTags: tasksRes.availableTags ?? state.taskAvailableTags,
          taskAvailablePages: tasksRes.availablePages ?? state.taskAvailablePages,
        }
      : {}),
    ...(calRes
      ? {
          calendarItems: calRes.items,
          calendarToday: calRes.today,
          calendarRange: state.calendarRange ?? calQuery,
        }
      : {}),
    ...(dayCtxRes ? { journalDayContext: dayCtxRes } : {}),
    ...(pagesMetaRes ? { pagesMeta: pagesMetaRes.pages } : {}),
    ...(periodicRes ? { periodicNotes: periodicRes } : {}),
    ...(habitsRes ? habitsPatch(habitsRes) : {}),
    ...(flashcardsRes
      ? {
          flashcards: flashcardsRes.cards,
          flashcardsDecks: flashcardsRes.decks ?? [],
          flashcardsDueCount: flashcardsRes.dueCount,
          flashcardsReviewedToday: flashcardsRes.reviewedToday,
        }
      : {}),
    ...(gymRes ? { gymSummary: gymRes, gymUnit: gymRes.unit } : {}),
    ...(templatesRes ? { templates: templatesRes.templates } : {}),
  }));

  if (hasVault && activePageId) {
    const lockAsked = askLock();
    const [page, backlinks, outline, richBlocks, statsRes, encStatus, commentsRes] =
      await Promise.all([
        client.call('page.read', { pageId: activePageId }).catch(() => null),
        client.call('page.backlinks', { pageId: activePageId }).catch(() => null),
        client.call('page.outline', { pageId: activePageId }).catch(() => null),
        client.call('page.richBlocks', { pageId: activePageId }).catch(() => null),
        client.call('stats.summary', { pageId: activePageId }).catch(() => null),
        client.call('encryption.status', { pageId: activePageId }).catch(() => null),
        client.call('comments.list', { pageId: activePageId }).catch(() => null),
      ]);
    if (get().vaultPath !== expectedVaultPath || get().activePageId !== activePageId) return;
    const shownPage = page && withoutLockedText(get(), page, lockAsked);
    set((state) => ({
      ...(page ? { activePage: shownPage } : {}),
      ...(backlinks ? { activePageBacklinks: backlinks } : {}),
      ...(outline ? { activePageOutline: outline.items } : {}),
      ...(richBlocks ? { activePageRichBlocks: richBlocks } : {}),
      ...(statsRes ? { activePageStats: statsRes.page ?? null, vaultStats: statsRes.vault } : {}),
      ...(encStatus
        ? { activePageEncryption: passagesAsShown(encStatus, activePageId, lockAsked) }
        : {}),
      lockStatus: answeredLock(state, lockAsked, encStatus),
      ...(commentsRes ? { activePageComments: commentsRes } : {}),
      ...(shownPage === page ? {} : NOTHING_OF_A_PAGE),
    }));
  }
}

let flowResetInFlight = false;
let flowResetSuppressingEvents = false;

const FLOW_TRANSIENT_STORAGE_KEYS = [
  BORDERLESS_SHEET_STORAGE_KEY,
  RESTRICTED_MODE_STORAGE_KEY,
  UI_ZOOM_STORAGE_KEY,
  'brulion.fontUi',
  'brulion.fontReading',
  'brulion.fontMono',
] as const;

function clearFlowTransientLocalStorage(): void {
  if (typeof window === 'undefined' || typeof window.localStorage === 'undefined') {
    return;
  }
  try {
    for (const key of FLOW_TRANSIENT_STORAGE_KEYS) {
      window.localStorage.removeItem(key);
    }
  } catch (err) {
    console.warn('[brulion-flow-harness] failed to clear transient localStorage keys:', err);
  }
}

const INITIAL_DATA_STATE = {
  windowTie: 'leads' as WindowTie,
  notebookIsAway: false,
  keptTextIsLetGo: false,
  ready: false,
  loading: false,
  error: null as string | null,
  client: null as BrulionClient | null,
  unsubscribe: null as (() => void) | null,
  nativeCleanup: null as (() => void) | null,

  platform: 'web' as PlatformKind,
  language: 'pl' as UiLanguage,
  dark: true,
  themeMode: 'system' as ThemeMode,
  newLook: true,
  borderlessSheet: INITIAL_BORDERLESS_SHEET,
  uiZoom: 1,
  accent: 'coral' as AccentName,
  customAccent: '',
  lightSurface: 'papier2',
  darkSurface: 'nocny2',
  interfaceScale: 100,
  density: 'comfortable' as UiDensity,
  uiFont: '',
  readingFont: '',
  monoFont: '',
  outlineStyle: 'dots' as OutlineStyle,
  reduceMotion: false,
  themeCssVars: {} as Record<string, string>,
  uiLayout: null as UiLayoutSnapshot | null,
  hotkeys: [] as HotkeyBindingDto[],

  vaultPath: '',
  vaultName: 'Brulion',
  recentVaults: [] as RecentVault[],
  isDocsVault: false,
  previousVaultPath: null as string | null,
  widgetRevision: 0,
  openedBehindLock: 0,
  flowResetEpoch: 0,

  activeDestination: 'journal' as DestinationKind,
  activePageId: null as string | null,
  activeExtensionId: null as string | null,
  activeExtensionViewId: null as string | null,
  activeFilePath: null as string | null,
  attachmentOpenRequest: null as { path: string; seq: number } | null,
  activeUrl: null as string | null,
  splitPageId: null as string | null,
  splitPage: null as PageDetail | null,
  activeThreadId: null as string | null,
  activeProjectFilter: null as string | null,
  activeTag: null as string | null,
  pendingPairOffer: null as { host?: string; code?: string; raw?: string } | null,
  selectedCalendarDate: '2026-12-07',
  navigationOrigin: null as { title: string; target: NavigateTarget } | null,
  arrivedFromPage: null as { id: string; title: string } | null,
  historyBack: [] as NavigateTarget[],
  historyForward: [] as NavigateTarget[],
  tabs: [] as TabItem[],
  activeTabId: '',

  sidebarOpen: true,
  inspectorOpen: true,
  inspectorTab: 'day' as InspectorTab,
  stackedPages: [] as StackedSidebarPage[],
  focusMode: false,
  stackedTabs: false,
  splitDirection: 'vertical' as 'vertical' | 'horizontal',
  restrictedMode: readPersistedRestrictedMode(),
  mobileDrawerOpen: false,
  mobileInspectorOpen: false,
  paletteOpen: false,
  switcherOpen: false,
  shortcutsOpen: false,
  conflictModalOpen: false,
  vaultSwitcherOpen: false,
  folderModal: null as FolderModalState,
  globalReplaceOpen: false,
  notificationsOpen: false,
  maintenanceModalOpen: false,
  maintenanceModalTab: 'backups' as MaintenanceTab,
  templatePickerOpen: false,
  appLockModalOpen: false,
  themePagesModalOpen: false,
  drawingBoardOpen: false,
  drawingDraftId: null as string | null,
  activeDrawingPath: null as string | null,
  drawingInsertTargetPageId: null as string | null,
  scanViewOpen: false,
  scanInsertTargetPageId: null as string | null,
  introOpen: false,
  introRerun: false,
  componentGalleryOpen: false,
  startScreenOpen: false,
  startScreenReason: 'first-run' as StartScreenReason,
  pendingNotebookStyle: 'outline' as 'outline' | 'document',
  defaultVaultPath: '',
  logsOpen: false,
  quickCaptureOpen: false,
  quickCaptureInitialText: '',
  trayPreviewOpen: false,
  desktopSettings: null as DesktopSettingsDto | null,
  ipcStatus: null as IpcStatusDto | null,
  updateStatus: null as AppUpdateStatusDto | null,
  updateDismissedSession: false,
  checkingUpdate: false,
  activeTimers: [] as GlobalTimerItem[],
  primaryTimerId: null as string | null,
  spellEnabled: false,
  spellAvailable: false,
  spellDictionaries: [] as SpellDictionaryStatusDto[],
  spellLanguages: ['en', 'pl', 'de'] as string[],
  spellDictionary: [] as string[],
  spellRevision: 0,
  writingPresets: [] as WritingPresetDto[],
  writingDialog: null as AppState['writingDialog'],
  toasts: [] as ToastItem[],

  tree: null as TreeListResult | null,
  journalDays: [] as JournalDay[],
  journalReadOn: '',
  journalDayContext: null as JournalDayContextResult | null,
  pagesMeta: [] as PageMetaEntry[],
  savedSearches: [] as SavedSearchDto[],
  totalDaysWithNotes: 0,
  todaySummary: null as TodaySummary | null,
  activePage: null as PageDetail | null,
  activePageBacklinks: {
    linked: [] as BacklinkItem[],
    unlinked: [] as BacklinkItem[],
    outgoing: [] as BacklinkItem[],
    outgoingUnlinked: [] as BacklinkItem[],
  } as PageBacklinksResult,
  activePageOutline: [] as OutlineHeading[],
  activePageRichBlocks: null as PageRichBlocksResult | null,
  activePageEncryption: null as EncryptionStatusResult | null,
  taskFilter: 'all' as TaskFilter,
  taskListParams: { filter: 'all' } as TasksListParams,
  taskSections: [] as TaskSection[],
  taskCounts: DEFAULT_TASK_COUNTS,
  taskAvailableTags: [] as string[],
  taskAvailablePages: [] as TaskPageOption[],
  taskQueryText: 'type:tasks status:open',
  savedTaskQueries: [] as SavedTaskQuery[],
  calendarItems: [] as CalendarItem[],
  calendarRange: null as { start: string; end: string; view: CalendarViewMode } | null,
  externalCalendarEvents: [] as ExternalCalendarEventDto[],
  externalCalendarSummaries: [] as CalDavCalendarSummaryDto[],
  calendarToday: '2026-12-07',
  caldavConfig: DEFAULT_CALDAV_CONFIG as CalDavConfigDto,
  caldavSyncing: false,
  caldavLastSyncError: '',
  searchQuery: '',
  searchSemantic: false,
  searchResults: [] as SearchResult[],
  searchAttachmentsPending: 0,
  searchExplain: null as string | null,
  searchError: null as string | null,
  tags: [] as TagEntry[],
  graph: { nodes: [], edges: [] } as GraphDataResult,
  commands: [] as CommandEntry[],
  recentCommandIds: [] as string[],
  syncStatus: DEFAULT_SYNC_STATUS,
  syncRecoveryKey: null as string | null,
  syncProgress: null as SyncProgressDto | null,
  syncPendingDeletions: [] as SyncDeletionItemDto[],
  syncDeletionGuardOpen: false,
  syncHistory: [] as SyncHistoryRunDto[],
  syncKeychain: DEFAULT_KEYCHAIN_STATUS as KeychainStatusDto,
  agentThreads: [] as AgentThread[],
  agentDevices: [] as LinkedDevice[],
  aiConfig: DEFAULT_AI_CONFIG as AiConfigDto,
  aiConfigLoading: false,
  aiConfigHydrated: false,
  scheduledRules: [] as ScheduleRuleDto[],
  scheduledDueCount: 0,
  webhookState: { ...DEFAULT_WEBHOOK_LIST, hooks: [] } as WebhookListDto,
  preferredSettingsSection: null as SettingsSectionId | null,
  settingsMobileSection: null as SettingsSectionId | null,
  settingsSearchOpen: false,
  preferredExtensionId: null as string | null,
  waitingAgentsCount: 0,
  runningAgentsCount: 0,
  upcomingReminder: null as UpcomingReminder | null,
  settings: null as AppSettingsSnapshot | null,
  extensions: [] as ExtensionSummary[],
  extensionOverlay: null as ExtensionAppOverlayDto | null,
  extensionsRevision: 0,
  vaultRevision: 0,
  bypassedViewReplacements: {} as Record<string, boolean>,
  projects: [] as CodeProjectSummary[],
  backupsInfo: null as BackupsListResult | null,
  ioFormats: null as IoFormatsResult | null,
  ioCapabilities: null as IoCapabilitiesDto | null,
  ioExportPlan: null as IoExportPlanResult | null,
  flashcards: [] as FlashcardItem[],
  flashcardsDecks: [] as FlashcardDeckSummary[],
  flashcardsDueCount: 0,
  flashcardsReviewedToday: 0,
  flashcardsUndoSteps: [] as unknown[][],
  flashcardsStats: null as FlashcardsStatsResult | null,
  flashcardsSettings: null as FlashcardsSettingsDto | null,
  habits: [] as HabitEntry[],
  habitsToday: '2026-12-07',
  habitsFileProblem: null,
  gymSummary: null as GymSummaryResult | null,
  gymUnit: 'kg' as GymUnit,
  activeCanvas: null as CanvasDocument | null,
  canvasRequestedId: null as string | null,
  activeBasePath: null as string | null,
  conflicts: [] as ConflictEntry[],
  attachments: [] as AttachmentItem[],
  attachmentsTotalBytes: 0,
  attachmentsKind: 'all' as AttachmentFilterKind,
  attachmentsQuery: '',
  attachmentsHydrated: false,
  lockStatus: DEFAULT_LOCK_STATUS,
  notifications: [] as NotificationItem[],
  notificationsUnreadCount: 0,
  trashItems: [] as TrashItemDto[],
  pageHistory: [] as HistoryEntryDto[],
  activeHistoryRead: null as HistoryReadResult | null,
  cleanupScan: null as CleanupScanResult | null,
  periodicNotes: null as PeriodicListResult | null,
  templates: [] as TemplateEntryDto[],
  activePageStats: null as PageStatsDto | null,
  vaultStats: null as VaultStatsDto | null,
  pageQr: null as PageQrResult | null,
  vimModeEnabled: false,
  vimMode: 'normal',
  vimStatusText: 'NORMAL',
  vimCommandBuffer: '',
  vimMessage: null as string | null,
  activePageComments: null as CommentListResult | null,
  themePages: [] as ThemePageDto[],
  activeThemePath: null as string | null,
  drawingsList: [] as DrawingSummaryDto[],
  encryptionLockRevision: 0,
  pendingCommentQuote: null as string | null,
  pendingCommentBlock: null as PendingCommentBlock | null,
  commentsBlockFilter: null as CommentsBlockFilter | null,
  pendingAgentPrompt: null as string | null,
  pendingInlineEncrypt: null as { pageId: string; text: string } | null,
  pendingJumpLine: null as { pageId: string; line: number } | null,
  lastPageRename: null as { from: string; to: string } | null,
  activeAiStream: null as ActiveAiStreamState | null,
  acpSetupNotice: null as string | null,
  aiChangeConflicts: {} as Record<string, string>,
  chatSidePaneOpen: false,
  chatPaneThreadId: null as string | null,
  aiReportTarget: null as AiReportTarget | null,
  mediaPlayer: null as GlobalMediaTrack | null,
  dictationOpen: false,
  dictationTarget: 'editor' as 'editor' | 'chat',
  userMacros: [] as UserMacroEntry[],
  macrosFileProblem: null as string | null,
  macroDialog: null as AppState['macroDialog'],
  extensionApprovalTarget: null as { extensionId: string; path?: string } | null,
  extensionQuestion: null as ExtSuspendedQuestionDto | null,
  extensionQuestionNative: null as ExtensionQuestionNativeContext | null,
  extensionSettingsTarget: null as { extensionId: string; extensionName?: string } | null,
  extensionContributions: [] as ExtensionContributionDto[],
};

export const useAppStore = create<AppState>((set, get) => ({
  ...INITIAL_DATA_STATE,

  bootstrap: async (providedClient) => {
    // A page that starts has shown no view yet; a store that is set up again while it shows
    // one (the browser build after a notebook was restored from a file) keeps that view.
    const pageStarts = !get().ready;
    const myBootstrap = bootstrapGuard.begin();
    aiConfigLoadGuard.invalidate();
    get().unsubscribe?.();
    get().nativeCleanup?.();
    if (providedClient) {
      set({
        client: providedClient,
        unsubscribe: null,
        nativeCleanup: null,
        loading: true,
        error: null,
      });
    } else {
      set({ unsubscribe: null, nativeCleanup: null, loading: true, error: null });
    }

    let unsubscribe: (() => void) | null = null;
    try {
      const client = providedClient ?? get().client ?? (await initWebRuntime()).client;
      if (get().client !== client) {
        set({ client });
      }
      let boot = await client.call('app.bootstrap', {});

      let resolvedDefaultVaultDir = '';
      if (!boot.vaultPath && isTauriRuntime()) {
        try {
          const defaultDir = await invoke<string>('default_vault_dir');
          const trimmedDir = typeof defaultDir === 'string' ? defaultDir.trim() : '';
          if (trimmedDir.length > 0) {
            resolvedDefaultVaultDir = trimmedDir;
            try {
              await client.call('vault.open', { path: trimmedDir });
            } catch {
              await client.call('vault.create', { name: 'Brulion', path: trimmedDir });
            }
            boot = await client.call('app.bootstrap', {});
          }
        } catch {
          // Unwritable filesystem or unavailable host command; fall through to empty-vault UI.
        }
      }

      // From here on another window may open the app, or lock it.
      unsubscribe = client.onAny((event) => {
        if (event.type === 'lock.changed') followAppLock(get, set, event.locked);
      });
      // Asked before anything else of the notebook: a locked shell refuses all of it. The start
      // ends at the lock screen then, and the unlock, in whichever window, starts again.
      const lockAsked = askLock();
      const lockRes = boot.vaultPath ? await client.call('lock.status', {}) : null;
      const locked = lockRes?.locked === true;

      const initialThemeMode: ThemeMode = boot.themeMode ?? 'system';
      if (initialThemeMode === 'system') {
        const osDark = systemPrefersDark();
        if (!locked && osDark !== null && osDark !== boot.dark) {
          const synced = await client.call('theme.setAppearance', {
            themeMode: 'system',
            dark: osDark,
          });
          boot = {
            ...boot,
            dark: synced.dark,
            themeMode: synced.themeMode ?? 'system',
            newLook: synced.newLook,
            themeCssVars: synced.cssVars,
          };
        }
      }

      applyThemeCssVars(boot.themeCssVars, {
        dark: boot.dark,
        outlineStyle: boot.outlineStyle,
        reduceMotion: boot.reduceMotion,
        surface: boot.dark ? (boot.darkSurface ?? 'nocny2') : (boot.lightSurface ?? 'papier2'),
        density: boot.density ?? 'comfortable',
        interfaceScale: boot.interfaceScale ?? 100,
        uiFont: boot.uiFont ?? '',
        readingFont: boot.readingFont ?? '',
        monoFont: boot.monoFont ?? '',
      });
      const borderlessSheet = readPersistedBorderlessSheet();
      syncBorderlessSheetAttribute(borderlessSheet);
      if (typeof document !== 'undefined') {
        document.documentElement.lang = boot.language;
      }

      if (locked) {
        const settings = await client.call('settings.get', {});
        if (!myBootstrap.isCurrent()) {
          unsubscribe();
          return;
        }
        const lockStatus = answeredLock(get(), lockAsked, lockRes);
        if (!lockStatus.locked) {
          // Another window opened the app while this one was starting.
          unsubscribe();
          await get().bootstrap();
          return;
        }
        set({
          // Another notebook was shown until now (one that is locked was restored from a file).
          ...(pageStarts ? {} : createVaultScopedResetState(boot.vaultPath)),
          unsubscribe,
          // (What was typed into a quick capture before the lock was known is only there.)
          nativeCleanup: isDesktopTauri(boot.platform) ? subscribeQuit() : null,
          ready: false,
          loading: false,
          error: null,
          platform: boot.platform,
          language: boot.language,
          dark: boot.dark,
          themeMode: boot.themeMode ?? 'system',
          newLook: boot.newLook,
          borderlessSheet,
          accent: boot.accent,
          themeCssVars: boot.themeCssVars,
          vaultPath: boot.vaultPath,
          vaultName: boot.vaultName || 'Brulion',
          settings,
          lockStatus,
        });
        return;
      }

      const handleEvent = (event: ShellEvent) => {
        if (flowResetSuppressingEvents) return;
        if (!isAboutThisWindow(get, set, event)) return;
        switch (event.type) {
          case 'theme.changed': {
            const surface = event.dark
              ? (event.darkSurface ?? get().darkSurface)
              : (event.lightSurface ?? get().lightSurface);
            applyThemeCssVars(event.cssVars, {
              dark: event.dark,
              outlineStyle: event.outlineStyle,
              reduceMotion: event.reduceMotion,
              surface,
              density: event.density ?? get().density,
              interfaceScale: event.interfaceScale ?? get().interfaceScale,
              uiFont: event.uiFont ?? get().uiFont,
              readingFont: event.readingFont ?? get().readingFont,
              monoFont: event.monoFont ?? get().monoFont,
            });
            set((state) => ({
              themeCssVars: event.cssVars,
              dark: event.dark,
              themeMode: event.themeMode ?? state.themeMode,
              newLook: event.newLook,
              accent: event.accent,
              customAccent: event.customAccent ?? state.customAccent,
              lightSurface: event.lightSurface ?? state.lightSurface,
              darkSurface: event.darkSurface ?? state.darkSurface,
              interfaceScale: event.interfaceScale ?? state.interfaceScale,
              density: event.density ?? state.density,
              uiFont: event.uiFont ?? state.uiFont,
              readingFont: event.readingFont ?? state.readingFont,
              monoFont: event.monoFont ?? state.monoFont,
              outlineStyle: event.outlineStyle,
              reduceMotion: event.reduceMotion,
              settings: state.settings
                ? {
                    ...state.settings,
                    dark: event.dark,
                    themeMode: event.themeMode ?? state.settings.themeMode,
                    newLook: event.newLook,
                    accent: event.accent,
                    customAccent: event.customAccent ?? state.settings.customAccent,
                    lightSurface: event.lightSurface ?? state.settings.lightSurface,
                    darkSurface: event.darkSurface ?? state.settings.darkSurface,
                    interfaceScale: event.interfaceScale ?? state.settings.interfaceScale,
                    density: event.density ?? state.settings.density,
                    uiFont: event.uiFont ?? state.settings.uiFont,
                    readingFont: event.readingFont ?? state.settings.readingFont,
                    monoFont: event.monoFont ?? state.settings.monoFont,
                    outlineStyle: event.outlineStyle,
                    reduceMotion: event.reduceMotion,
                  }
                : state.settings,
            }));
            break;
          }
          case 'sync.status': {
            set({ syncStatus: normalizeSyncStatus(event.status) });
            // The shell tells the status when a conflict copy or the note it is of appeared,
            // changed or went (a sync, another program, the app itself): the banner's list and
            // the bell follow it, and a change of any other note costs no reading of them.
            void followConflicts(get);
            break;
          }
          case 'reminder.upcoming': {
            set({ upcomingReminder: normalizeUpcomingReminderCountdown(event.reminder) });
            break;
          }
          case 'agent.status': {
            set({
              waitingAgentsCount: event.waitingCount,
              runningAgentsCount: event.runningCount,
            });
            const ticket = agentsListOrder.begin();
            void client
              .call('agents.list', {})
              .then((list) => {
                if (ticket.take()) {
                  set({
                    agentThreads: withAnsweredThreads(get().agentThreads, list.threads),
                    agentDevices: list.devices,
                    waitingAgentsCount: list.waitingCount,
                    runningAgentsCount: list.runningCount,
                  });
                }
                freeTextOfGoneThreads(get);
              })
              .catch(() => {});
            break;
          }
          case 'vault.changed': {
            if (event.reason === 'created' && event.vaultPath === get().vaultPath) {
              clearExtMacroCache();
              set((state) => ({ vaultRevision: state.vaultRevision + 1 }));
              // Told after `createVault` had its answer: what was typed since is the new notebook's.
              // (What was kept there before stays with it. The answer does not say whether the
              // folder had a notebook already, whose drafts would be lost.)
              followNotebook(get, event.vaultPath);
              break;
            }
            if (event.reason === 'deleted' || event.reason === 'created') {
              // A notebook deleted, or made anew at a path, starts without the drafts kept there.
              forgetNotebookSessionDrafts(event.vaultPath);
              clearExtMacroCache();
            }
            if (event.reason === 'closed') {
              clearExtMacroCache();
            } else if (get().vaultPath) {
              set((state) => ({ vaultRevision: state.vaultRevision + 1 }));
              if (consumeOwnEditorVaultEvent(event.vaultPath, event.reason)) {
                break;
              }
              // (Only the board view of this window asks for that reason: `saveCanvas`.)
              const { activeDestination, vaultPath } = get();
              if (
                event.reason === 'canvas' &&
                event.vaultPath === vaultPath &&
                activeDestination === 'canvas'
              ) {
                isCoreBehindCanvas = true;
                break;
              }
              followNotebook(get, event.vaultPath);
            }
            break;
          }
          case 'encryption.locked': {
            const asked = askLock();
            const { pageId, timeOver, byHand } = event;
            const drafts = timeOver ? 'hide' : byHand ? 'drop by hand' : 'drop';
            const keys = pageId ? null : { keyringCount: 0 };
            // (Only then does the shell still take what is typed: after any other lock its keys are
            // gone, and waiting for the refusal would leave the text on the screen.)
            const saved = timeOver ? flushEditsOfLockedNotes(pageId) : Promise.resolve();
            notesLockShown = saved.then(() => {
              if (get().client !== client) return;
              return showNotesLocked(get, set, asked, keys, drafts, pageId);
            });
            break;
          }
          case 'encryption.decrypted': {
            releaseCaptureDrafts({ vaultPath: get().vaultPath, pageId: event.pageId });
            break;
          }
          case 'lock.changed': {
            followAppLock(get, set, event.locked);
            break;
          }
          case 'extensions.changed': {
            const extensionsTicket = extensionsGuard.begin();
            const contributionsTicket = contributionsGuard.begin();
            // (The commands and the layout belong to the notebook that is open now, too.)
            const notebook = get().vaultPath;
            set((state) => ({ extensionsRevision: state.extensionsRevision + 1 }));
            void Promise.all([
              client.call('extensions.list', {}).catch(() => null),
              client.call('commands.list', {}).catch(() => null),
              client.call('layout.get', {}).catch(() => null),
              client.call('extensions.contributions', {}).catch(() => null),
            ]).then(([extRes, cmdsRes, layoutRes, contribRes]) => {
              if (get().client !== client || get().vaultPath !== notebook) return;
              const newest = extensionsTicket.isCurrent();
              set((state) => ({
                ...(extRes && newest
                  ? {
                      extensions: extRes.extensions,
                      extensionOverlay: extRes.overlay ?? null,
                    }
                  : {}),
                ...(cmdsRes
                  ? {
                      commands: cmdsRes.commands,
                      recentCommandIds: cmdsRes.recentIds,
                    }
                  : {}),
                ...(layoutRes ? { uiLayout: layoutRes } : {}),
                ...(contribRes && contributionsTicket.isCurrent()
                  ? { extensionContributions: contribRes.items }
                  : {}),
                bypassedViewReplacements: state.bypassedViewReplacements,
              }));
              if (extRes && newest) {
                void reconcileDisabledExtensionState(client, get, set);
                get().followLuauExtensions({ changed: true });
              }
              // "Settings of Gym" changed the unit or the rest time the shown summary is in.
              if (get().gymSummary) void get().loadGymSummary(8);
            });
            break;
          }
          case 'settings.changed': {
            const next = event.settings;
            const prevLang = get().language;
            const languageChanged = Boolean(next.language && next.language !== prevLang);
            if (typeof document !== 'undefined' && next.language) {
              document.documentElement.lang = next.language;
            }
            applyEditorSettingsToDom(next);
            set((state) => {
              const prev = state.settings;
              const nextVimEnabled =
                typeof next.vimMode === 'boolean' ? next.vimMode : state.vimModeEnabled;
              const vimChanged = state.vimModeEnabled !== nextVimEnabled;
              const widgetRelevantChanged =
                !state.isDocsVault &&
                Boolean(
                  languageChanged ||
                    (prev &&
                      (prev.language !== next.language ||
                        prev.remindersEnabled !== next.remindersEnabled)),
                );
              return {
                settings: next,
                language: next.language ?? state.language,
                dark: typeof next.dark === 'boolean' ? next.dark : state.dark,
                themeMode: next.themeMode ?? state.themeMode,
                newLook: typeof next.newLook === 'boolean' ? next.newLook : state.newLook,
                accent: next.accent ?? state.accent,
                customAccent: next.customAccent ?? state.customAccent,
                lightSurface: next.lightSurface ?? state.lightSurface,
                darkSurface: next.darkSurface ?? state.darkSurface,
                interfaceScale: next.interfaceScale ?? state.interfaceScale,
                density: next.density ?? state.density,
                uiFont: next.uiFont ?? state.uiFont,
                readingFont: next.readingFont ?? state.readingFont,
                monoFont: next.monoFont ?? state.monoFont,
                outlineStyle: next.outlineStyle ?? state.outlineStyle,
                reduceMotion:
                  typeof next.reduceMotion === 'boolean' ? next.reduceMotion : state.reduceMotion,
                vimModeEnabled: nextVimEnabled,
                ...(vimChanged
                  ? {
                      vimMode: 'normal',
                      vimStatusText: 'NORMAL',
                      vimCommandBuffer: '',
                      vimMessage: null,
                    }
                  : {}),
                ...(widgetRelevantChanged ? { widgetRevision: state.widgetRevision + 1 } : {}),
              };
            });
            if (languageChanged) {
              void client
                .call('commands.list', {})
                .then((cmdList) => {
                  if (get().client !== client) return;
                  set({
                    commands: cmdList.commands,
                    recentCommandIds: cmdList.recentIds,
                  });
                })
                .catch(() => {});
              if (!get().isDocsVault) {
                void refreshLocalizedData(client, get, set);
              }
            }
            break;
          }
          case 'navigate': {
            lastNavigateEvent = {
              count: lastNavigateEvent.count + 1,
              target: JSON.stringify(event.target),
            };
            void get().navigate(event.target);
            break;
          }
          case 'toast': {
            const actionCommandId = event.actionCommandId;
            get().pushToast({
              id: event.id,
              message: event.message,
              tone: event.tone,
              actionLabel: event.actionLabel,
              onAction: actionCommandId
                ? () => {
                    if (actionCommandId.startsWith('ext-cmd:')) {
                      const rest = actionCommandId.slice('ext-cmd:'.length);
                      const tab = rest.indexOf('\t');
                      if (tab > 0 && tab < rest.length - 1) {
                        void get().runExtensionCommand(rest.slice(0, tab), rest.slice(tab + 1));
                        return;
                      }
                    }
                    void get().runCommand(actionCommandId);
                  }
                : undefined,
            });
            break;
          }
        }
      };

      unsubscribe();
      unsubscribe = client.onAny(handleEvent);

      const subscribeSystemColorScheme = (): (() => void) => {
        if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
          return () => {};
        }
        const mq = window.matchMedia('(prefers-color-scheme: dark)');
        const sync = (osDark: boolean) => {
          if (get().themeMode === 'system' && osDark !== get().dark) {
            void get().setAppearance({ themeMode: 'system', dark: osDark });
          }
        };
        const onColorSchemeChange = (event: MediaQueryListEvent) => sync(event.matches);
        const onVisibilityChange = () => {
          if (typeof document !== 'undefined' && document.visibilityState === 'visible') {
            sync(mq.matches);
          }
        };
        mq.addEventListener?.('change', onColorSchemeChange);
        if (typeof document !== 'undefined') {
          document.addEventListener('visibilitychange', onVisibilityChange);
        }
        return () => {
          mq.removeEventListener?.('change', onColorSchemeChange);
          if (typeof document !== 'undefined') {
            document.removeEventListener('visibilitychange', onVisibilityChange);
          }
        };
      };

      const hasAiConfigStore =
        (client.transportKind === 'tauri' && isTauriRuntime()) ||
        (client.transportKind === 'wasm' && isWasmRuntime());

      if (!boot.vaultPath) {
        const emptyCleanups: Array<() => void> = [subscribeSystemColorScheme()];
        if (isTauriRuntime()) {
          emptyCleanups.push(subscribeLiveUiStateReporting());
        }
        if (isDesktopTauri(boot.platform)) {
          emptyCleanups.push(subscribeQuit());
        }
        const todayIso = currentIsoDate();
        set({
          ...createVaultScopedResetState(''),
          ready: true,
          loading: false,
          error: null,
          unsubscribe,
          nativeCleanup: combineCleanups(emptyCleanups),
          platform: boot.platform,
          language: boot.language,
          dark: boot.dark,
          themeMode: boot.themeMode ?? 'system',
          newLook: boot.newLook,
          borderlessSheet,
          accent: boot.accent,
          outlineStyle: boot.outlineStyle,
          reduceMotion: boot.reduceMotion,
          themeCssVars: boot.themeCssVars,
          vaultPath: '',
          vaultName: boot.vaultName || 'Brulion',
          recentVaults: boot.recentVaults,
          isDocsVault: false,
          previousVaultPath: null,
          vaultSwitcherOpen: true,
          agentDevices: [],
          aiConfigLoading: hasAiConfigStore,
          aiConfigHydrated: !hasAiConfigStore,
          calendarToday: todayIso,
          selectedCalendarDate: todayIso,
          commands: [],
          recentCommandIds: [],
          settings: null,
          projects: [],
          ioFormats: null,
          habitsToday: todayIso,
          lockStatus: {
            ...DEFAULT_LOCK_STATUS,
            enabled: false,
            locked: false,
            encryptedVault: false,
          },
        });
        if (hasAiConfigStore) {
          await get().loadAiConfig().catch(() => {});
        }
        return;
      }

      // First phase: only what the first frame — the journal or the tab that was selected, and
      // the shell around it — is drawn from. Every call here waits behind the one before it in
      // the shell, so the rest (the data of the other views) is asked for after `ready`.
      const journalReadOn = localTodayIso();
      const [tree, journal, tabsRes, settingsRes, layoutRes] = await Promise.all([
        client.call('tree.list', {}),
        client.call('journal.list', {}),
        client.call('tabs.state', {}),
        client.call('settings.get', {}),
        client.call('layout.get', {}).catch(() => null),
      ]);
      // A tab of a user extension is enabled only once the extension list is known; without it
      // the tab would be taken for a disabled one and closed. Built-in extensions count as
      // enabled until the list arrives (`isExtensionEnabled`).
      const extensionsRes = tabsRes.tabs.some((tab) => tab.target.destination === 'extension')
        ? await client.call('extensions.list', {}).catch(() => null)
        : null;
      if (!myBootstrap.isCurrent()) {
        // A newer start took over while this one was asking: it sets everything up itself.
        unsubscribe();
        return;
      }
      const todayIso = journal.todaySummary.date || currentIsoDate();
      const dayTicket = calendarPickGuard.begin();

      const nativeCleanups: Array<() => void> = [subscribeSystemColorScheme()];
      if (isTauriRuntime()) {
        nativeCleanups.push(subscribeLiveUiStateReporting());
      }
      if (isDesktopTauri(boot.platform)) {
        nativeCleanups.push(subscribeQuit());
      }
      if (isAndroidTauri(boot.platform)) {
        nativeCleanups.push(
          subscribeAndroidActivation((activation) => {
            openAndroidActivation(activation, get);
          }),
        );
      }

      set({
        ready: true,
        loading: false,
        error: null,
        unsubscribe,
        nativeCleanup: combineCleanups(nativeCleanups),
        platform: boot.platform,
        language: boot.language,
        dark: boot.dark,
        themeMode: boot.themeMode ?? 'system',
        newLook: boot.newLook,
        borderlessSheet,
        accent: boot.accent,
        customAccent: boot.customAccent ?? '',
        lightSurface: boot.lightSurface ?? 'papier2',
        darkSurface: boot.darkSurface ?? 'nocny2',
        interfaceScale: boot.interfaceScale ?? 100,
        density: boot.density ?? 'comfortable',
        uiFont: boot.uiFont ?? '',
        readingFont: boot.readingFont ?? '',
        monoFont: boot.monoFont ?? '',
        outlineStyle: boot.outlineStyle,
        reduceMotion: boot.reduceMotion,
        themeCssVars: boot.themeCssVars,
        vaultPath: boot.vaultPath,
        ...boardOfNotebook(boot.vaultPath),
        vaultName: boot.vaultName,
        recentVaults: boot.recentVaults,
        isDocsVault: Boolean(boot.isDocsVault),
        previousVaultPath: boot.previousVaultPath ?? null,
        vaultSwitcherOpen: false,
        tree,
        journalDays: journal.days,
        journalReadOn,
        journalDayContext: null,
        totalDaysWithNotes: journal.totalDaysWithNotes,
        todaySummary: journal.todaySummary,
        upcomingReminder: normalizeUpcomingReminderCountdown(journal.todaySummary.nextAlarm),
        tabs: tabsRes.tabs,
        activeTabId: tabsRes.activeTabId,
        calendarToday: todayIso,
        selectedCalendarDate: todayIso,
        habitsToday: todayIso,
        attachmentsKind: 'all',
        attachmentsQuery: '',
        attachmentsHydrated: false,
        aiConfigLoading: hasAiConfigStore,
        aiConfigHydrated: !hasAiConfigStore,
        settings: settingsRes,
        vimModeEnabled: Boolean(settingsRes.vimMode),
        ...(extensionsRes
          ? {
              extensions: extensionsRes.extensions,
              extensionOverlay: extensionsRes.overlay ?? null,
            }
          : {}),
        uiLayout: layoutRes ?? null,
        ...(layoutRes?.sidebarHidden ? { sidebarOpen: false } : {}),
        lockStatus: answeredLock(get(), lockAsked, lockRes),
      });

      // The shell outlives the page. When the page is loaded again within one run of the app
      // (the WebView's recovery, the recovery screen's "Reload") the shell still has its tabs
      // and which of them is selected, while this store starts on the journal: the view follows
      // the selected tab — its destination, page or extension view — loaded as when the tab is
      // selected by hand, and in the same turn as the state above, so the journal is not drawn
      // first. A new start of the app has the journal's tab selected: nothing to do.
      const bootState = get();
      const selectedTab = pageStarts
        ? tabsRes.tabs.find((tab) => tab.id === tabsRes.activeTabId)
        : undefined;
      const hasDisabledTab = tabsRes.tabs.some((tab) => !targetIsEnabled(bootState, tab.target));
      const currentViewDisabled = !targetIsEnabled(bootState, currentTargetFromState(bootState));
      let restoringView: Promise<void> | null = null;
      if (hasDisabledTab || currentViewDisabled) {
        if (
          selectedTab &&
          targetIsEnabled(bootState, selectedTab.target) &&
          !showsTarget(bootState, selectedTab.target)
        ) {
          // Restore the enabled selected tab synchronously first so the journal does not flash,
          // then prune any inactive disabled-extension tabs.
          const navPromise = get()
            .navigate(selectedTab.target, { openTab: false, recordHistory: false })
            .catch(() => {});
          restoringView = navPromise.then(() =>
            reconcileDisabledExtensionState(client, get, set, { alignActiveView: false }).catch(
              () => {},
            ),
          );
        } else {
          restoringView = reconcileDisabledExtensionState(client, get, set, {
            alignActiveView: pageStarts,
          }).catch(() => {});
        }
      } else if (selectedTab && !showsTarget(bootState, selectedTab.target)) {
        restoringView = get()
          .navigate(selectedTab.target, { openTab: false, recordHistory: false })
          // A page that cannot be read has said so itself (`navigate`); nothing here takes
          // the started app back.
          .catch(() => {});
      }

      applyEditorSettingsToDom(settingsRes);

      // Second phase: the data of the views that are not the first one, asked for now that the
      // first frame is on its way (and after the restored tab's own calls above).
      const hydrating = hydrateBootstrapData({
        client,
        get,
        set,
        bootstrap: myBootstrap,
        vaultPath: boot.vaultPath,
        todayIso,
        dayTicket,
        extensionsKnown: extensionsRes !== null,
        pageStarts,
        hasAiConfigStore,
      });

      if (resolvedDefaultVaultDir) {
        set({ defaultVaultPath: resolvedDefaultVaultDir });
      }

      // Query parameters allow launching directly into the welcome wizard or start screen
      // (mirroring legacy `--intro` / `--onboarding` flags).
      let forcedSurface: 'intro' | 'start' | null = null;
      if (typeof window !== 'undefined' && typeof window.location?.search === 'string') {
        const params = new URLSearchParams(window.location.search);
        if (params.get('intro') === '1' || params.has('intro')) {
          forcedSurface = 'intro';
        } else if (
          params.get('onboarding') === '1' ||
          params.get('start') === '1' ||
          params.has('onboarding')
        ) {
          forcedSurface = 'start';
        }
      }
      if (forcedSurface === 'intro') {
        set({ introOpen: true, introRerun: false, startScreenOpen: false });
      } else if (forcedSurface === 'start') {
        set({
          startScreenOpen: true,
          startScreenReason: boot.recentVaults.length > 0 ? 'switch' : 'first-run',
          introOpen: false,
        });
      }

      if (isTauriRuntime()) {
        if (!resolvedDefaultVaultDir) {
          void invoke<string>('default_vault_dir')
            .then((dir) => {
              const trimmed = typeof dir === 'string' ? dir.trim() : '';
              if (trimmed) set({ defaultVaultPath: trimmed });
            })
            .catch(() => {});
        }
        void invoke<Partial<DesktopSettingsDto>>('desktop_get_settings')
          .then((raw) => {
            if (!raw || typeof raw !== 'object') return;
            const merged: DesktopSettingsDto = {
              ...DEFAULT_DESKTOP_SETTINGS,
              ...raw,
            };
            set((state) => ({
              desktopSettings: merged,
              ...(forcedSurface === null &&
              typeof raw.onboardingCompleted === 'boolean' &&
              !raw.onboardingCompleted &&
              !state.introOpen &&
              !state.startScreenOpen
                ? { introOpen: true, introRerun: false }
                : {}),
            }));
          })
          .catch(() => {});
      }

      if (isAndroidTauri(boot.platform)) {
        void syncAndroidRemindersFromBackend(
          client,
          boot.platform,
          get().settings,
          () => get().isDocsVault,
        );
        void takeAndroidActivation()
          .then((activation) => {
            if (activation) {
              openAndroidActivation(activation, get);
            }
          })
          .catch(() => {});
      }

      // Whoever waits for the start gets the tab's view loaded and the rest of the data in. The
      // app itself did not wait: it has been `ready` since the first phase.
      await restoringView;
      await hydrating;
    } catch (err) {
      unsubscribe?.();
      if (!myBootstrap.isCurrent()) return;
      const failure = normalizeRpcError(err);
      if (failure.code === 'locked') {
        // The lock was taken while the notebook was loading (the phone put away right after the
        // unlock): the next start asks for it first and ends at the lock screen.
        await get().bootstrap();
        return;
      }
      if (failure.code === 'other_vault') {
        // Another notebook was opened meanwhile. A note's window starts with its own or not at all.
        if (get().windowTie === 'stays') set({ notebookIsAway: true, loading: false });
        else await get().bootstrap();
        return;
      }
      set({
        ready: false,
        loading: false,
        error: failure.message,
      });
    }
  },

  resetForFlow: async (snapshotJson, opts) => {
    const tTotalStart = performance.now();
    assertFlowHarnessActive('resetForFlow');
    if (flowResetInFlight) {
      throw new Error('resetForFlow is already in progress');
    }

    const currentClient = get().client;
    if (!currentClient) {
      throw new Error('resetForFlow requires an active mounted BrulionClient');
    }
    if (currentClient.transportKind !== 'wasm') {
      throw new Error(
        `resetForFlow requires a brulion-wasm transport (active: '${currentClient.transportKind}')`,
      );
    }
    const bridge = opts?.bridge ?? getGlobalWasmBridge();
    if (!bridge) {
      throw new Error('resetForFlow requires an initialized brulion-wasm bridge');
    }
    if (typeof bridge.importSnapshot !== 'function') {
      throw new Error('brulion-wasm bridge does not support importSnapshot');
    }

    const parsedHeader = parseAndValidateFlowSnapshot(snapshotJson);
    const hasClockOption = opts?.clockUtcMs !== undefined;
    if (hasClockOption) {
      validateFixedClockInputs(opts.clockUtcMs ?? null, opts.timeZone ?? null);
      if (typeof bridge.setFixedClock !== 'function') {
        throw new Error('brulion-wasm bridge does not support setFixedClock');
      }
    }

    flowResetInFlight = true;
    const prevClock = getFixedDateMirror();
    let clockUpdated = false;
    try {
      setWasmPersistenceHarnessBypass(true);
      await cancelActiveWasmPersistenceSaves();

      if (hasClockOption) {
        setFlowFixedClock(opts.clockUtcMs ?? null, opts.timeZone ?? null, bridge);
        clockUpdated = true;
      }

      const tImportStart = performance.now();
      flowResetSuppressingEvents = true;
      try {
        bridge.importSnapshot(snapshotJson);
      } catch (importErr) {
        if (clockUpdated) {
          if (prevClock) {
            setFlowFixedClock(prevClock.utcMs, prevClock.timeZone, bridge);
          } else {
            setFlowFixedClock(null, null, bridge);
          }
        }
        throw importErr;
      } finally {
        flowResetSuppressingEvents = false;
      }
      const backendResetMs = performance.now() - tImportStart;

      if (opts?.suppressMotion !== undefined) {
        setFlowMotionSuppressed(opts.suppressMotion);
      }

      if (parsedHeader.language) {
        await loadLanguage(parsedHeader.language);
      }

      const {
        unsubscribe,
        nativeCleanup,
        windowTie: currentWindowTie,
        vaultPath: prevVaultPath,
        flowResetEpoch: prevFlowResetEpoch,
        encryptionLockRevision: prevEncryptionLockRevision,
      } = get();

      unsubscribe?.();
      nativeCleanup?.();
      resetScriptedAcpForFlowHarness();

      bootstrapGuard.invalidate();
      navGuard.invalidate();
      drawingOpenGuard.invalidate();
      calendarLoadGuard.invalidate();
      androidReminderSyncGuard.invalidate();
      canvasLoadGuard.invalidate();
      canvasSaveGuard.invalidate();
      canvasFollowGuard.invalidate();
      calendarPickGuard.invalidate();
      tasksLoadGuard.invalidate();
      searchGuard.invalidate();
      splitPaneGuard.invalidate();
      attachmentsLoadGuard.invalidate();
      aiConfigLoadGuard.invalidate();
      macrosGuard.invalidate();
      conflictsGuard.invalidate();
      extensionsGuard.invalidate();
      contributionsGuard.invalidate();
      extTimersGuard.invalidate();
      agentsListOrder.begin().take();

      lockOrder.asked += 1;
      Object.assign(lockOrder, {
        status: lockOrder.asked,
        keys: lockOrder.asked,
        unlocked: lockOrder.asked,
        opened: lockOrder.asked,
      });
      textLocks.notes.clear();
      textLocks.every = lockOrder.asked;

      luauFollowed = { key: '', ran: false };
      docsVaultTransitionInFlight = false;
      cleanupActiveAcpThreadStream();
      resetCoreRefreshCoordination();
      clearAllToastTimers();
      cancelScrollToFragment();
      recentToastSignatures.clear();
      if (prevVaultPath) {
        forgetCaptureDrafts(prevVaultPath);
      }
      if (parsedHeader.vaultPath && parsedHeader.vaultPath !== prevVaultPath) {
        forgetCaptureDrafts(parsedHeader.vaultPath);
      }
      forgetSecretSessionDrafts();
      clearAllSessionDrafts();
      keepQuitDraftsAgain();
      useUnsavedSources.getState().answer(true);
      getActiveVaultAssetUrls()?.clear();
      suspendedDrawingBoard = null;
      encryptedTextUsedAt = null;
      listsBehindLock = null;
      isJournalBehindLock = false;
      refusedByLock.clear();
      answeredThreadIds.clear();
      deletedHere.clear();
      unreadAppLockToast = '';
      lastNavigateEvent = { count: 0, target: '' };

      clearFlowTransientLocalStorage();
      syncBorderlessSheetAttribute(true);
      applyUiZoom(1);

      set({
        ...INITIAL_DATA_STATE,
        windowTie: currentWindowTie,
        client: currentClient,
        borderlessSheet: true,
        restrictedMode: false,
        uiZoom: 1,
        flowResetEpoch: prevFlowResetEpoch + 1,
        encryptionLockRevision: prevEncryptionLockRevision + 1,
      });

      resetJsErrorLog();
      resetQaCoverage();

      await get().bootstrap(currentClient);
      await loadLanguage(get().language);

      const settled = get();
      if (settled.error) {
        throw new Error(`resetForFlow bootstrap failed: ${settled.error}`);
      }
      return {
        ok: true,
        vaultPath: settled.vaultPath,
        language: settled.language,
        dark: settled.dark,
        backendResetMs,
        totalResetMs: performance.now() - tTotalStart,
      };
    } finally {
      flowResetInFlight = false;
    }
  },

  dispose: () => {
    const { unsubscribe, nativeCleanup, client } = get();
    bootstrapGuard.invalidate();
    aiConfigLoadGuard.invalidate();
    macrosGuard.invalidate();
    conflictsGuard.invalidate();
    extensionsGuard.invalidate();
    contributionsGuard.invalidate();
    extTimersGuard.invalidate();
    luauFollowed = { key: '', ran: false };
    docsVaultTransitionInFlight = false;
    cleanupActiveAcpThreadStream();
    resetCoreRefreshCoordination();
    clearAllToastTimers();
    cancelScrollToFragment();
    recentToastSignatures.clear();
    clearAllSessionDrafts();
    keepQuitDraftsAgain();
    suspendedDrawingBoard = null;
    encryptedTextUsedAt = null;
    unsubscribe?.();
    nativeCleanup?.();
    client?.dispose();
    const borderlessSheet = readPersistedBorderlessSheet();
    syncBorderlessSheetAttribute(borderlessSheet);
    set({ ...INITIAL_DATA_STATE, borderlessSheet });
  },

  refreshCoreData: () => {
    if (!get().client) return Promise.resolve();
    const epoch = coreRefreshGuard.watch();

    if (coreRefreshInFlight) {
      coreRefreshQueued = true;
      if (!coreRefreshQueuedPromise) {
        coreRefreshQueuedPromise = new Promise<void>((resolve) => {
          coreRefreshQueuedResolve = resolve;
        });
      }
      return coreRefreshQueuedPromise;
    }

    const executePass = async (): Promise<void> => {
      if (!epoch.isCurrent()) return;
      const {
        client,
        vaultPath: expectedVaultPath,
        taskFilter,
        taskListParams,
        activePageId,
        activeDestination,
        calendarRange,
      } = get();
      if (!client) return;
      const effectiveTaskParams: TasksListParams = {
        ...taskListParams,
        filter: taskFilter,
      };
      // (Nothing that was read before a lock is shown after it: the unlock reads it again.)
      const isOver = () =>
        !epoch.isCurrent() || get().vaultPath !== expectedVaultPath || get().lockStatus.locked;
      const shouldFetchGraph = activeDestination === 'graph' || get().inspectorTab === 'graph';
      const coreEditorTicket = editorMutationGuard.watch();
      const coreDerivedTicket = derivedRefreshGuard.watch();
      const agentsTicket = agentsListOrder.begin();
      const journalReadOn = localTodayIso();
      const [tree, journal, tasksRes, tagsRes, graphRes, tabsRes, notificationsRes, agentsRes] =
        await Promise.all([
          client.call('tree.list', {}),
          client.call('journal.list', {}),
          client.call('tasks.list', effectiveTaskParams),
          client.call('tags.list', {}),
          shouldFetchGraph ? client.call('graph.data', {}) : Promise.resolve(null),
          client.call('tabs.state', {}),
          client.call('notifications.list', {}).catch(() => null),
          client.call('agents.list', {}).catch(() => null),
        ]);
      if (isOver()) return;

      const todayIso = journal.days.find((d) => d.isToday)?.date ?? journal.todaySummary.date;
      const fallbackRange =
        (todayIso ? monthRangeForIsoDate(todayIso) : null) ??
        monthRangeForIsoDate(get().calendarToday) ??
        currentMonthRange();
      const calQuery = calendarRange ?? {
        start: fallbackRange.start,
        end: fallbackRange.end,
        view: 'month' as CalendarViewMode,
      };

      const [calRes, dayCtxRes] = await Promise.all([
        client
          .call('calendar.range', {
            start: calQuery.start,
            end: calQuery.end,
            view: calQuery.view,
          })
          .catch(() => null),
        client.call('journal.dayContext', todayIso ? { date: todayIso } : {}).catch(() => null),
      ]);
      if (isOver()) return;

      const editorMutatedDuringCore =
        !coreEditorTicket.isCurrent() || inFlightEditorCommands.length > 0;
      const derivedStaleDuringCore = !coreDerivedTicket.isCurrent();
      const agentsListIsNewest = agentsRes !== null && agentsTicket.take();

      set((state) => ({
        ...nextWidgetRevisionPatch(state),
        ...(!derivedStaleDuringCore
          ? {
              tree,
              taskSections: tasksRes.sections,
              taskCounts: tasksRes.counts,
              taskAvailableTags: tasksRes.availableTags ?? state.taskAvailableTags,
              taskAvailablePages: tasksRes.availablePages ?? state.taskAvailablePages,
              tags: tagsRes.tags,
              ...(dayCtxRes ? { journalDayContext: dayCtxRes } : {}),
            }
          : {}),
        ...(!editorMutatedDuringCore
          ? {
              journalDays: journal.days,
              journalReadOn,
              totalDaysWithNotes: journal.totalDaysWithNotes,
            }
          : {}),
        todaySummary: journal.todaySummary,
        upcomingReminder: normalizeUpcomingReminderCountdown(journal.todaySummary.nextAlarm),
        ...(graphRes ? { graph: graphRes } : {}),
        tabs: tabsRes.tabs,
        activeTabId: tabsRes.activeTabId,
        ...(notificationsRes
          ? {
              notifications: notificationsRes.items,
              notificationsUnreadCount: notificationsRes.unreadCount,
            }
          : {}),
        ...(calRes
          ? {
              calendarItems: calRes.items,
              calendarToday: calRes.today,
              calendarRange: state.calendarRange ?? calQuery,
            }
          : {}),
        ...(agentsRes && agentsListIsNewest
          ? (() => {
              const streamingId = state.activeAiStream?.threadId ?? null;
              const streamingThread = streamingId
                ? state.agentThreads.find((th) => th.id === streamingId) ?? null
                : null;
              const nextThreads = streamingThread
                ? [
                    streamingThread,
                    ...agentsRes.threads.filter((th) => th.id !== streamingThread.id),
                  ]
                : agentsRes.threads;
              return {
                agentThreads: withAnsweredThreads(state.agentThreads, nextThreads),
                agentDevices: agentsRes.devices,
                waitingAgentsCount: agentsRes.waitingCount,
                runningAgentsCount: Math.max(
                  agentsRes.runningCount,
                  streamingThread ? 1 : 0,
                ),
              };
            })()
          : {}),
      }));
      if (
        get().activeDestination === 'page' &&
        activeDestination === 'page' &&
        activePageId &&
        get().activePageId === activePageId
      ) {
        const pageReadEditorTicket = editorMutationGuard.watch();
        const pageReadDerivedTicket = derivedRefreshGuard.watch();
        const lockAsked = askLock();
        try {
          const [page, backlinks, outline, richBlocks, statsRes, encStatus, commentsRes] =
            await Promise.all([
              client.call('page.read', { pageId: activePageId }),
              client.call('page.backlinks', { pageId: activePageId }),
              client.call('page.outline', { pageId: activePageId }),
              client.call('page.richBlocks', { pageId: activePageId }).catch(() => null),
              client.call('stats.summary', { pageId: activePageId }).catch(() => null),
              client.call('encryption.status', { pageId: activePageId }).catch(() => null),
              client.call('comments.list', { pageId: activePageId }).catch(() => null),
            ]);
          if (isOver()) return;
          if (get().activeDestination !== 'page' || get().activePageId !== activePageId) return;
          const lockedMeanwhile = withoutLockedText(get(), page, lockAsked) !== page;
          const editorMutatedDuringPageRead =
            !pageReadEditorTicket.isCurrent() ||
            inFlightEditorCommands.length > 0 ||
            unlockedSince(get().activePage, page, lockAsked) ||
            lockedMeanwhile;
          const derivedStaleDuringPageRead = !pageReadDerivedTicket.isCurrent();
          set((state) => ({
            ...(!editorMutatedDuringPageRead ? { activePage: page } : {}),
            ...(!editorMutatedDuringPageRead && !derivedStaleDuringPageRead
              ? {
                  activePageBacklinks: backlinks,
                  activePageOutline: outline.items,
                  activePageRichBlocks: richBlocks,
                  activePageStats: statsRes ? (statsRes.page ?? null) : state.activePageStats,
                  vaultStats: statsRes?.vault ?? state.vaultStats,
                }
              : {}),
            // (A lock asks for it again: these passages were read before it.)
            ...(lockedSince(activePageId, lockAsked) ? {} : { activePageEncryption: encStatus }),
            ...(lockedMeanwhile ? {} : { activePageComments: commentsRes }),
            lockStatus: answeredLock(state, lockAsked, encStatus),
          }));
        } catch {
          // Page may have been deleted; keep current state safe.
        }
      }
      const currentSplitId = get().splitPageId;
      if (currentSplitId) {
        const splitReadEditorTicket = editorMutationGuard.watch();
        const splitLockAsked = askLock();
        try {
          const splitPage = await client.call('page.read', { pageId: currentSplitId });
          if (isOver()) return;
          const editorMutatedDuringSplitRead =
            !splitReadEditorTicket.isCurrent() ||
            inFlightEditorCommands.length > 0 ||
            unlockedSince(get().splitPage, splitPage, splitLockAsked) ||
            withoutLockedText(get(), splitPage, splitLockAsked) !== splitPage;
          if (!editorMutatedDuringSplitRead && get().splitPageId === currentSplitId) {
            set({ splitPage });
          }
        } catch (err) {
          // (A locked shell reads no page: that one is there after the unlock.)
          if (
            epoch.isCurrent() &&
            get().splitPageId === currentSplitId &&
            normalizeRpcError(err).code !== 'locked'
          ) {
            set({ splitPageId: null, splitPage: null });
          }
        }
      }
      if (epoch.isCurrent() && isAndroidTauri(get().platform) && !get().isDocsVault) {
        await syncAndroidRemindersFromBackend(
          client,
          get().platform,
          get().settings,
          () => get().isDocsVault,
        );
      }
    };

    const runLoop = async (): Promise<void> => {
      // A pass that fails (a locked shell refuses it) ends neither the passes that wait behind it
      // nor the loop's own end: left "in flight", it would make every later refresh wait for good.
      const errors: unknown[] = [];
      const pass = async (): Promise<void> => {
        try {
          await executePass();
        } catch (err) {
          // (The notebook it was about is not open any more: that is read anew by whoever opened
          // another one.)
          if (normalizeRpcError(err).code !== 'other_vault') errors.push(err);
        }
      };
      await pass();
      while (coreRefreshQueued && epoch.isCurrent()) {
        coreRefreshQueued = false;
        const resolveQueued = coreRefreshQueuedResolve;
        coreRefreshQueuedPromise = null;
        coreRefreshQueuedResolve = null;
        await pass();
        resolveQueued?.();
      }
      if (epoch.isCurrent()) {
        coreRefreshInFlight = null;
      }
      if (errors.length > 0) throw errors[0];
    };

    const loopPromise = runLoop();
    coreRefreshInFlight = loopPromise;
    return loopPromise;
  },

  navigate: async (rawTarget, options = {}) => {
    if (!get().client) return;
    // (Its ticket is taken before the first await: `openPage` counts on it.)
    const navTicket = navGuard.begin();
    const leave = leaveSources((editor) => navigationLeaves(editor, rawTarget));
    if (leave !== true && (!(await leave) || !navTicket.isCurrent())) return;
    const state = get();
    const { client } = state;
    if (!client) return;

    // Central file-type routing: `.base` and `.canvas` files open in BasesView / CanvasView,
    // never as raw YAML/JSON inside PageView.
    let target = rawTarget;
    if (target.destination === 'page' && target.pageId) {
      const special = resolveSpecialFileRoute(target.pageId, state.attachments);
      if (special) {
        target = {
          ...special,
          ...(target.originTitle ? { originTitle: target.originTitle } : {}),
          ...(target.originTarget ? { originTarget: target.originTarget } : {}),
        };
      }
    }

    // Central P0-1 gate: never allow history, stale tabs, or command navigation to enter a
    // destination owned by a disabled built-in or user extension.
    const gatedToJournal = !targetIsEnabled(state, target);
    if (gatedToJournal) {
      target = { destination: 'journal' };
    }

    cancelScrollToFragment();
    const recordHistory = options.recordHistory !== false;
    const prev = currentTargetFromState(state);
    const sameSpot =
      prev.destination === target.destination &&
      prev.pageId === target.pageId &&
      prev.threadId === target.threadId &&
      prev.extensionId === target.extensionId &&
      prev.viewId === target.viewId &&
      prev.baseId === target.baseId &&
      prev.canvasId === target.canvasId &&
      prev.filePath === target.filePath &&
      prev.url === target.url;

    const nextBack =
      recordHistory && !sameSpot && targetIsEnabled(state, prev)
        ? [...state.historyBack.slice(-19), prev]
        : state.historyBack;

    if (!sameSpot) {
      const pending = pendingDerivedRefresh;
      if (pending) {
        const shouldFlush =
          pending.client === client &&
          pending.vaultPath === state.vaultPath &&
          !state.lockStatus.locked &&
          pending.encryptionLockRevision === state.encryptionLockRevision;
        // Only invalidate `derivedRefreshGuard` when dropping a stale pending refresh without
        // flushing. If no edit refresh is pending, navigating must not discard an in-flight
        // `refreshCoreData` snapshot (`tree`, `tasks`, `tags`, `journalDayContext`). When
        // flushing, `executeDerivedRefresh` begins a fresh guard ticket synchronously.
        cancelPendingDerivedRefresh(!shouldFlush);
        if (shouldFlush) {
          // Flush vault-level indexes (`tree`, `tasks`, `tags`) without issuing stale page-scoped
          // RPCs (`page.backlinks`/`outline`/`richBlocks`/`stats`) for the page being left.
          void executeDerivedRefresh(
            pending.client,
            pending.vaultPath,
            pending.pageId,
            pending.encryptionLockRevision,
            false,
            get,
            set,
          );
        }
      }
    }

    let nextInspectorTab: InspectorTab = state.inspectorTab;
    if (state.inspectorTab !== 'stack') {
      if (target.destination === 'journal') {
        nextInspectorTab = 'day';
      } else if (target.destination === 'page') {
        nextInspectorTab = target.originTitle ? 'links' : 'outline';
      } else if (
        state.inspectorTab === 'outline' ||
        state.inspectorTab === 'links' ||
        state.inspectorTab === 'comments'
      ) {
        // A view without a page — Tasks, Calendar, Search — has no outline, links or comments
        // to show: the day's plan stands there instead of "Open a page…".
        nextInspectorTab = 'day';
      }
    }

    let nextActiveThreadId = target.threadId ?? state.activeThreadId;
    const nextProjectFilter =
      target.destination === 'agents' ? (target.project ?? null) : state.activeProjectFilter;
    if (target.destination === 'agents' && target.project && !target.threadId) {
      const matching = state.agentThreads.find((th) => th.project === target.project);
      if (matching) {
        nextActiveThreadId = matching.id;
      }
    }

    const keepSettingsMobileDetail =
      target.destination === 'settings' && state.preferredSettingsSection !== null;

    if (target.date) calendarPickGuard.invalidate();
    set({
      activeDestination: target.destination,
      activePageId: target.pageId ?? null,
      activeExtensionId: target.extensionId ?? null,
      activeExtensionViewId: target.viewId ?? null,
      activeFilePath: target.filePath ?? null,
      activeUrl: target.url ?? null,
      activeBasePath:
        target.destination === 'bases' && target.baseId
          ? target.baseId
          : state.activeBasePath,
      activeThreadId: nextActiveThreadId,
      activeProjectFilter: nextProjectFilter,
      activeTag: target.tag ?? state.activeTag,
      selectedCalendarDate: target.date ?? state.selectedCalendarDate,
      navigationOrigin:
        target.originTitle && target.originTarget
          ? { title: target.originTitle, target: target.originTarget }
          : null,
      arrivedFromPage: options.arrivedFromPage ?? null,
      historyBack: nextBack,
      // Arriving where the user already is (closing a background tab, re-selecting the open
      // page) is no step forward: the forward history stays.
      historyForward: recordHistory && !sameSpot ? [] : state.historyForward,
      inspectorTab: nextInspectorTab,
      mobileDrawerOpen: false,
      mobileInspectorOpen: false,
      settingsMobileSection: keepSettingsMobileDetail ? state.settingsMobileSection : null,
      settingsSearchOpen: false,
      paletteOpen: false,
      switcherOpen: false,
      shortcutsOpen: false,
      componentGalleryOpen: false,
      conflictModalOpen: false,
      vaultSwitcherOpen: false,
      globalReplaceOpen: false,
      notificationsOpen: false,
      maintenanceModalOpen: false,
      templatePickerOpen: false,
      appLockModalOpen: false,
      themePagesModalOpen: false,
      drawingBoardOpen: false,
      writingDialog: null,
    });

    let tabTitle: string | undefined;
    if (target.destination === 'page' && target.pageId) {
      const lockAsked = askLock();
      try {
        const [read, backlinks, outline, richBlocks, statsRes, encStatus, commentsRes] =
          await Promise.all([
            client.call('page.read', { pageId: target.pageId }),
            client.call('page.backlinks', { pageId: target.pageId }).catch(() => ({
              linked: [],
              unlinked: [],
              outgoing: [],
              outgoingUnlinked: [],
            })),
            client.call('page.outline', { pageId: target.pageId }).catch(() => ({ items: [] })),
            client.call('page.richBlocks', { pageId: target.pageId }).catch(() => null),
            client.call('stats.summary', { pageId: target.pageId }).catch(() => null),
            client.call('encryption.status', { pageId: target.pageId }).catch(() => null),
            client.call('comments.list', { pageId: target.pageId }).catch(() => null),
          ]);
        if (!navTicket.isCurrent()) {
          return;
        }
        set((state) => {
          const lockStatus = answeredLock(state, lockAsked, encStatus);
          const nextState = { ...state, lockStatus };
          const status = passagesAsShown(encStatus, target.pageId!, lockAsked, nextState);
          let page = withoutLockedText(nextState, read, lockAsked);
          if (
            status !== null &&
            status.isEncryptedNote &&
            !status.isUnlocked &&
            lockAsked >= lockOrder.opened &&
            isOpenEncryptedPage(page)
          ) {
            page = blankLockedPage(page);
          }
          tabTitle = page.title;
          const shown = page === read;
          return {
            activePage: page,
            activePageBacklinks: shown ? backlinks : NOTHING_OF_A_PAGE.activePageBacklinks,
            activePageOutline: shown ? outline.items : NOTHING_OF_A_PAGE.activePageOutline,
            activePageRichBlocks: shown ? richBlocks : NOTHING_OF_A_PAGE.activePageRichBlocks,
            activePageStats: shown ? (statsRes?.page ?? null) : NOTHING_OF_A_PAGE.activePageStats,
            vaultStats: statsRes?.vault ?? state.vaultStats,
            activePageEncryption: status,
            lockStatus,
            activePageComments: shown ? commentsRes : NOTHING_OF_A_PAGE.activePageComments,
          };
        });
      } catch (err) {
        if (!navTicket.isCurrent()) {
          return;
        }
        set({
          activePage: null,
          activePageBacklinks: {
            linked: [],
            unlinked: [],
            outgoing: [],
            outgoingUnlinked: [],
          },
          activePageOutline: [],
          activePageRichBlocks: null,
          activePageStats: null,
          activePageEncryption: null,
          activePageComments: null,
        });
        get().pushToast({
          id: `page-read-err-${Date.now()}`,
          message: normalizeRpcError(err).message,
          tone: 'danger',
        });
        return;
      }
    } else if (target.destination !== 'page') {
      set({
        activePageRichBlocks: null,
        activePageStats: null,
        activePageEncryption: null,
        activePageComments: null,
      });
    }

    if (!navTicket.isCurrent()) {
      return;
    }

    if (target.destination === 'journal') {
      get()
        .loadPeriodicNotes()
        .catch((err: unknown) => {
          const reason = normalizeRpcError(err).message;
          void diagLogEvent('app', 'warning', `the periodic notes were not read: ${reason}`);
        });
    } else if (target.destination === 'calendar') {
      const targetDate = target.date;
      const existingRange = get().calendarRange;
      const useExisting =
        existingRange &&
        (!targetDate || (targetDate >= existingRange.start && targetDate <= existingRange.end));
      const fallback =
        monthRangeForIsoDate(targetDate || get().selectedCalendarDate || get().calendarToday) ??
        currentMonthRange();
      const start = useExisting ? existingRange.start : fallback.start;
      const end = useExisting ? existingRange.end : fallback.end;
      const view = useExisting ? existingRange.view : 'month';
      void get().loadCalendar(start, end, view);
    } else if (target.destination === 'extensions') {
      void get().loadExtensions();
    } else if (target.destination === 'projects') {
      void get().loadProjects();
    } else if (target.destination === 'tasks') {
      void get().loadSavedTaskQueries();
    } else if (target.destination === 'flashcards') {
      if (isExtensionEnabled(get().extensions, 'fiszki')) {
        void Promise.all([
          get().loadFlashcards(),
          get().loadFlashcardsStats(),
          get().loadFlashcardsSettings(),
        ]);
      }
    } else if (target.destination === 'habits') {
      if (isExtensionEnabled(get().extensions, 'nawyki')) {
        void get().loadHabits();
      }
    } else if (target.destination === 'gym') {
      if (isExtensionEnabled(get().extensions, 'silownia')) {
        void get().loadGymSummary();
      }
    } else if (target.destination === 'graph') {
      void client
        .call('graph.data', {})
        .then((graphRes) => set({ graph: graphRes }))
        .catch(() => {});
    } else if (target.destination === 'bases') {
      if (target.baseId) {
        tabTitle = target.baseId.split('/').pop() || target.baseId;
      }
    } else if (target.destination === 'canvas') {
      if (target.canvasId) {
        tabTitle = target.canvasId.split('/').pop() || target.canvasId;
      }
      // (The board that is on its way, or was open last, not an empty one in its place.)
      const { activeCanvas, canvasRequestedId } = get();
      const canvasId = target.canvasId ?? canvasRequestedId ?? activeCanvas?.id ?? 'canvas-main';
      get()
        .loadCanvas(canvasId)
        .catch((err: unknown) => sayCanvasNotOpened(get, canvasId, err));
    } else if (target.destination === 'attachments') {
      if (target.filePath) {
        set((s) => ({
          attachmentOpenRequest: {
            path: target.filePath!,
            seq: (s.attachmentOpenRequest?.seq ?? 0) + 1,
          },
          attachmentsHydrated: false,
        }));
        void get().loadAttachments('all', '');
      } else {
        set({ attachmentOpenRequest: null });
        void get().loadAttachments();
      }
    } else if (target.destination === 'settings') {
      void Promise.all([
        get().loadBackups(),
        get().loadIoFormats(),
        get().loadConflicts(),
        get().loadLockStatus(),
      ]);
    }

    const activeTabAfterNav = get().tabs.find((tab) => tab.id === get().activeTabId);
    const activeTabDisagreesAfterGate =
      gatedToJournal && activeTabAfterNav?.target.destination !== 'journal';
    if (options.openTab !== false || activeTabDisagreesAfterGate) {
      const tabsState = await client.call('tabs.open', {
        target,
        title: tabTitle,
        activate: true,
        replace: options.newTab !== true,
      });
      if (!navTicket.isCurrent()) {
        return;
      }
      set({ tabs: tabsState.tabs, activeTabId: tabsState.activeTabId });
    }
  },

  goBack: async () => {
    // Asked before the history changes, not only by `navigate`: the user may stay.
    const leave = get().historyBack.length === 0 || leaveSources(isInMainView);
    if (leave !== true && !(await leave)) return;
    const state = get();
    const { historyBack } = state;
    if (historyBack.length === 0) return;
    let idx = historyBack.length - 1;
    while (idx >= 0 && !targetIsEnabled(state, historyBack[idx]!)) {
      idx -= 1;
    }
    if (idx < 0) {
      set({ historyBack: [] });
      if (state.client && !targetIsEnabled(state, currentTargetFromState(state))) {
        await reconcileDisabledExtensionState(state.client, get, set, { alignActiveView: true });
      }
      return;
    }
    const prev = historyBack[idx]!;
    const current = currentTargetFromState(state);
    const keepCurrent = targetIsEnabled(state, current);
    set((s) => ({
      historyBack: s.historyBack.slice(0, idx),
      historyForward: keepCurrent
        ? [current, ...s.historyForward.slice(0, 19)]
        : s.historyForward,
    }));
    await get().navigate(prev, { recordHistory: false });
  },

  goForward: async () => {
    const leave = get().historyForward.length === 0 || leaveSources(isInMainView);
    if (leave !== true && !(await leave)) return;
    const state = get();
    const { historyForward } = state;
    if (historyForward.length === 0) return;
    let idx = 0;
    while (idx < historyForward.length && !targetIsEnabled(state, historyForward[idx]!)) {
      idx += 1;
    }
    if (idx >= historyForward.length) {
      set({ historyForward: [] });
      if (state.client && !targetIsEnabled(state, currentTargetFromState(state))) {
        await reconcileDisabledExtensionState(state.client, get, set, { alignActiveView: true });
      }
      return;
    }
    const next = historyForward[idx]!;
    const current = currentTargetFromState(state);
    const keepCurrent = targetIsEnabled(state, current);
    set((s) => ({
      historyForward: s.historyForward.slice(idx + 1),
      historyBack: keepCurrent ? [...s.historyBack.slice(-19), current] : s.historyBack,
    }));
    await get().navigate(next, { recordHistory: false });
  },

  selectTab: async (tabId) => {
    const wanted = get().tabs.find((t) => t.id === tabId);
    if (!wanted) return;
    const leave = leaveSources((editor) => navigationLeaves(editor, wanted.target));
    if (leave !== true && !(await leave)) return;
    const state = get();
    const { client, tabs } = state;
    if (!client) return;
    const tab = tabs.find((t) => t.id === tabId);
    if (!tab) return;
    if (!targetIsEnabled(state, tab.target)) {
      await reconcileDisabledExtensionState(client, get, set, { alignActiveView: true });
      return;
    }
    const res = await client.call('tabs.select', { tabId });
    set({ tabs: res.tabs, activeTabId: res.activeTabId });
    const selected = res.tabs.find((t) => t.id === res.activeTabId) ?? tab;
    if (!targetIsEnabled(get(), selected.target)) {
      await reconcileDisabledExtensionState(client, get, set, { alignActiveView: true });
      return;
    }
    await get().navigate(selected.target, { openTab: false });
  },

  closeTab: async (tabId) => {
    const { client, activeTabId } = get();
    if (!client) return;
    const leave = tabId !== activeTabId || leaveSources(isInMainView);
    if (leave !== true && !(await leave)) return;
    const res = await client.call('tabs.close', { tabId });
    set({ tabs: res.tabs, activeTabId: res.activeTabId });
    const active = res.tabs.find((t) => t.id === res.activeTabId);
    if (active) {
      if (!targetIsEnabled(get(), active.target)) {
        await reconcileDisabledExtensionState(client, get, set, { alignActiveView: true });
        return;
      }
      await get().navigate(active.target, { openTab: false });
    }
  },

  openPage: async (pageId, options) => {
    const arrivedFromPage =
      options?.fromLink && options.title && options.target
        ? {
            id: options.target.pageId ?? options.target.destination,
            title: options.title,
          }
        : null;
    const clean = stripPageTargetFragment(pageId);
    if (!options?.asNote && DRAWING_FILE_RE.test(clean)) {
      const hit = findVaultAttachment(clean, get().attachments);
      const resolvedPath = hit ? hit.path : clean;
      const client = get().client;
      if (client) {
        // The board opens over the page and replaces no navigation, so a page that is still
        // loading goes on loading: a later navigation cancels the drawing, not the reverse.
        const navTicket = navGuard.watch();
        const drawingTicket = drawingOpenGuard.begin();
        let openBoard = false;
        try {
          await client.call('drawing.read', { path: resolvedPath });
          openBoard = true;
        } catch (err) {
          openBoard = drawingErrorOpensBoard(normalizeRpcError(err).code);
        }
        if (!navTicket.isCurrent() || !drawingTicket.isCurrent()) return;
        if (openBoard) {
          get().openDrawingBoard({ path: resolvedPath, insertIntoPageId: null });
          return;
        }
      }
      if (!/\.excalidraw\.md$/i.test(clean)) {
        await get().navigate(
          {
            destination: 'attachments',
            filePath: resolvedPath,
            originTitle: options?.title,
            originTarget: options?.target,
          },
          { arrivedFromPage },
        );
        return;
      }
    }
    const special = resolveSpecialFileRoute(pageId, get().attachments);
    if (special) {
      let specialWithHeading = special;
      if (
        special.destination === 'pdf' &&
        special.filePath &&
        !special.filePath.includes('#page=') &&
        options?.heading
      ) {
        const pageMatch = /^page=(\d+)$/i.exec(options.heading.trim());
        if (pageMatch) {
          specialWithHeading = { ...special, filePath: `${special.filePath}#page=${pageMatch[1]}` };
        }
      }
      await get().navigate(
        {
          ...specialWithHeading,
          originTitle: options?.title,
          originTarget: options?.target,
        },
        { arrivedFromPage },
      );
      return;
    }
    const navigation = get().navigate(
      {
        destination: 'page',
        pageId,
        originTitle: options?.title,
        originTarget: options?.target,
      },
      { arrivedFromPage },
    );
    // `navigate` takes its ticket before its first await: this is our navigation's.
    const navTicket = navGuard.watch();
    await navigation;
    const after = get();
    if (
      !navTicket.isCurrent() ||
      after.activeDestination !== 'page' ||
      after.activePageId !== pageId
    ) {
      return;
    }
    if (typeof options?.line === 'number' && Number.isFinite(options.line) && options.line >= 0) {
      const resolvedPageId = after.activePage?.id || pageId;
      set({ pendingJumpLine: { pageId: resolvedPageId, line: Math.floor(options.line) } });
    }
    if (options?.heading?.trim()) {
      scheduleScrollToFragment(options.heading.trim());
    }
  },

  clearPendingJumpLine: () => set({ pendingJumpLine: null }),

  openJournalDay: async (date, origin) => {
    const { client } = get();
    if (!client) return;
    try {
      const day = await client.call('journal.dayPage', { date });
      await get().openPage(day.pageId, origin);
    } catch (err) {
      get().pushToast({
        id: `journal-day-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    }
  },

  followLink: async (target, options) => {
    const pagePart = wikiLinkPagePart(target);
    const rawBeforePipe = target.split('|')[0] ?? target;
    const hashIdx = rawBeforePipe.indexOf('#');
    const fragPart = hashIdx >= 0 ? rawBeforePipe.slice(hashIdx + 1).trim() : '';

    // Same-page `#heading` or vault-wide `#^block-id` link
    if (!pagePart) {
      if (!fragPart) return;
      if (fragPart.startsWith('^')) {
        const refId = fragPart.slice(1).trim();
        if (refId && !scrollToDomFragment(fragPart)) {
          const { client } = get();
          if (client) {
            try {
              const refs = await client.call('editor.blockRefs', { query: refId });
              const hit = refs.items.find(
                (b) =>
                  b.explicitId?.toLowerCase() === refId.toLowerCase() ||
                  b.blockId.toLowerCase() === refId.toLowerCase(),
              );
              if (hit && hit.pageId) {
                await get().openPage(hit.pageId, { ...options?.origin, heading: fragPart });
                return;
              }
            } catch {
              // Ignore ref lookup failures and fall through to same-page scroll attempt.
            }
          }
        }
      } else {
        scrollToDomFragment(fragPart);
      }
      return;
    }

    const resolveOrRefreshAttachment = async (name: string) => {
      const cached = findVaultAttachment(name, get().attachments);
      if (cached) return cached;
      const c = get().client;
      if (!c) return null;
      try {
        const res = await c.call('attachments.list', {});
        const fetched = findVaultAttachment(name, res.items);
        if (fetched) {
          set({ attachments: res.items, attachmentsHydrated: true });
          return fetched;
        }
      } catch {
        // Ignore attachment list errors
      }
      return null;
    };

    if (/\.pdf$/i.test(pagePart)) {
      const hit = await resolveOrRefreshAttachment(pagePart);
      const resolvedPath = hit ? hit.path : pagePart.includes('/') ? pagePart : null;
      if (resolvedPath) {
        const pageMatch = /page=(\d+)/i.exec(fragPart);
        const filePath = pageMatch ? `${resolvedPath}#page=${pageMatch[1]}` : resolvedPath;
        await get().navigate({ destination: 'pdf', filePath });
      }
      return;
    }

    if (/\.base$/i.test(pagePart)) {
      const hit = await resolveOrRefreshAttachment(pagePart);
      const baseId = hit ? hit.path : pagePart;
      await get().navigate({ destination: 'bases', baseId });
      return;
    }

    if (/\.canvas$/i.test(pagePart)) {
      const hit = await resolveOrRefreshAttachment(pagePart);
      const canvasId = hit ? hit.path : pagePart;
      await get().navigate({ destination: 'canvas', canvasId });
      return;
    }

    if (/\.(?:svg|excalidraw|excalidraw\.md)$/i.test(pagePart)) {
      const hit = await resolveOrRefreshAttachment(pagePart);
      const resolvedPath =
        hit?.path ?? drawingPageOf(pagePart, get()) ?? (pagePart.includes('/') ? pagePart : null);
      if (resolvedPath) {
        get().openDrawingBoard({ path: resolvedPath, insertIntoPageId: options?.fromPageId });
      }
      return;
    }

    const pages = get().tree?.folders.flatMap((folder) => folder.pages) ?? [];
    const known = resolvePageByWikilink(pages, pagePart);
    if (known) {
      await get().openPage(known.id, { ...options?.origin, heading: fragPart });
      return;
    }
    if (pagePart.includes('.') && !/\.(?:md|markdown|mdenc|encrypted)$/i.test(pagePart)) {
      const attHit = get().attachmentsHydrated
        ? findVaultAttachment(pagePart, get().attachments)
        : await resolveOrRefreshAttachment(pagePart);
      if (attHit) {
        await get().navigate({ destination: 'attachments', filePath: attHit.path });
        return;
      }
    }
    const { client } = get();
    if (!client || NON_NOTE_FILE_RE.test(pagePart)) return;
    // (As in `createPage`: a link that leads to no page yet makes one.)
    const leave = leaveSources(isInMainView);
    if (leave !== true && !(await leave)) return;
    try {
      const followed = await client.call('page.followLink', {
        target: pagePart,
        ...(options?.fromPageId ? { fromPageId: options.fromPageId } : {}),
      });
      if (followed.created) await get().refreshCoreData();
      await get().openPage(followed.pageId, { ...options?.origin, heading: fragPart });
    } catch (err) {
      get().pushToast({
        id: `follow-link-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    }
  },

  setActiveTag: (tag) => set({ activeTag: tag }),

  setPendingPairOffer: (offer) => set({ pendingPairOffer: offer }),

  snoozeReminder: async (pageId, line, minutes) => {
    const { client } = get();
    if (!client) return false;
    try {
      const res = await client.call('reminders.snooze', {
        pageId,
        line,
        minutes,
      });
      const snoozed = Boolean(res?.snoozed);
      if (snoozed) {
        await get().refreshCoreData();
      }
      return snoozed;
    } catch {
      return false;
    }
  },

  dismissMissedReminders: async (params = {}) => {
    const { client, journalDays } = get();
    if (!client) return 0;
    try {
      const res = await client.call('reminders.dismissMissed', params);
      const todayIso = journalDays.find((d) => d.isToday)?.date;
      const ctx = await client
        .call('journal.dayContext', todayIso ? { date: todayIso } : {})
        .catch(() => null);
      if (ctx) {
        set({ journalDayContext: ctx });
      } else {
        const dismissedSet = new Set<string>([
          ...(params.id ? [params.id] : []),
          ...(params.ids ?? []),
        ]);
        set((state) => ({
          journalDayContext: state.journalDayContext
            ? {
                ...state.journalDayContext,
                missedReminders:
                  dismissedSet.size === 0
                    ? []
                    : state.journalDayContext.missedReminders.filter(
                        (m) => !dismissedSet.has(m.id),
                      ),
              }
            : null,
        }));
      }
      return res.dismissed;
    } catch {
      return 0;
    }
  },

  fetchPageRichBlocks: async (pageId) => {
    const { client } = get();
    if (!client) return null;
    try {
      return await client.call('page.richBlocks', { pageId });
    } catch {
      return null;
    }
  },

  loadPageRichBlocks: async (pageId) => {
    const { client } = get();
    if (!client) return;
    try {
      const richBlocks = await client.call('page.richBlocks', { pageId });
      if (get().activePageId === pageId) {
        set({ activePageRichBlocks: richBlocks });
      }
    } catch {
      if (get().activePageId === pageId) {
        set({ activePageRichBlocks: null });
      }
    }
  },

  createPage: async (title, folderId) => {
    const { client } = get();
    // Asked before the page is made, not only by `navigate`: whoever stays wants no empty one.
    const leave = leaveSources(isInMainView);
    if (!client || (leave !== true && !(await leave))) return null;
    const created = await client.call('page.create', { title, folderId });
    set((state) => nextWidgetRevisionPatch(state));
    await get().refreshCoreData();
    await get().navigate({ destination: 'page', pageId: created.id });
    return created;
  },

  createNewPage: async (title, folderId) => {
    const { client } = get();
    if (!client) return null;
    const created = await createNewPageRpc(client, title, folderId);
    set((state) => nextWidgetRevisionPatch(state));
    // (Made: another try would make a second one.)
    await get()
      .refreshCoreData()
      .catch((err: unknown) => notebookNotRead('a new page', err));
    await get().navigate({ destination: 'page', pageId: created.id });
    return created;
  },

  createFolder: async (name, parentFolderId) => {
    const { client, language } = get();
    if (!client) return null;
    const trimmed = name.trim();
    if (!trimmed) return null;
    try {
      const created = await client.call('folder.create', {
        name: trimmed,
        ...(parentFolderId ? { parentFolderId } : {}),
      });
      await get().refreshCoreData();
      get().pushToast({
        id: `folder-create-${Date.now()}`,
        message:
          language === 'pl'
            ? `Utworzono folder „${created.folderName}”`
            : language === 'de'
              ? `Ordner „${created.folderName}“ erstellt`
              : `Created folder "${created.folderName}"`,
        tone: 'success',
      });
      return created;
    } catch (err) {
      get().pushToast({
        id: `folder-create-err-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
      return null;
    }
  },

  renameFolder: async (folderId, name) => {
    const { client, language } = get();
    if (!client) return null;
    const trimmed = name.trim();
    if (!trimmed) return null;
    try {
      const result = await client.call('folder.rename', { folderId, name: trimmed });
      const oldPrefix = `${result.oldPath}/`;
      set((state) => {
        const retargetId = (id: string | null): string | null =>
          id && id.startsWith(oldPrefix) ? `${result.path}/${id.slice(oldPrefix.length)}` : id;
        const nextActivePageId = retargetId(state.activePageId);
        const nextActivePage =
          state.activePage && state.activePage.id.startsWith(oldPrefix)
            ? {
                ...state.activePage,
                id: `${result.path}/${state.activePage.id.slice(oldPrefix.length)}`,
                folderId: result.folderId,
                folderName: result.folderName,
              }
            : state.activePage;
        return {
          activePageId: nextActivePageId,
          activePage: nextActivePage,
          splitPageId: retargetId(state.splitPageId),
        };
      });
      await get().refreshCoreData();
      get().pushToast({
        id: `folder-rename-${Date.now()}`,
        message: translate(language, 'folderModalRenamedToast', { name: result.path }),
        tone: 'success',
      });
      return result;
    } catch (err) {
      get().pushToast({
        id: `folder-rename-err-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
      return null;
    }
  },

  moveFolder: async (folderId, targetFolderId) => {
    const { client, language } = get();
    if (!client) return null;
    try {
      const result = await client.call('folder.move', { folderId, targetFolderId });
      const oldPrefix = `${result.oldPath}/`;
      set((state) => {
        const retargetId = (id: string | null): string | null =>
          id && id.startsWith(oldPrefix) ? `${result.path}/${id.slice(oldPrefix.length)}` : id;
        const nextActivePageId = retargetId(state.activePageId);
        const nextActivePage =
          state.activePage && state.activePage.id.startsWith(oldPrefix)
            ? {
                ...state.activePage,
                id: `${result.path}/${state.activePage.id.slice(oldPrefix.length)}`,
                folderId: result.folderId,
                folderName: result.folderName,
              }
            : state.activePage;
        return {
          activePageId: nextActivePageId,
          activePage: nextActivePage,
          splitPageId: retargetId(state.splitPageId),
        };
      });
      await get().refreshCoreData();
      get().pushToast({
        id: `folder-move-${Date.now()}`,
        message: translate(language, 'folderModalMovedToast', { name: result.path }),
        tone: 'success',
      });
      return result;
    } catch (err) {
      get().pushToast({
        id: `folder-move-err-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
      return null;
    }
  },

  deleteFolder: async (folderId) => {
    const { client, language } = get();
    if (!client) return null;
    try {
      const result = await client.call('folder.delete', { folderId });
      const prefix = `${result.path}/`;
      set((state) => ({
        activePageId:
          state.activePageId && state.activePageId.startsWith(prefix) ? null : state.activePageId,
        activePage:
          state.activePage && state.activePage.id.startsWith(prefix) ? null : state.activePage,
        splitPageId:
          state.splitPageId && state.splitPageId.startsWith(prefix) ? null : state.splitPageId,
      }));
      await get().refreshCoreData();
      if (result.deleted) {
        get().pushToast({
          id: `folder-delete-${Date.now()}`,
          message: translate(language, 'treeCtxFolderDeleted', { name: result.path }),
          tone: 'neutral',
        });
      }
      return result;
    } catch (err) {
      get().pushToast({
        id: `folder-delete-err-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
      return null;
    }
  },

  renamePage: async (pageId, title) => {
    const { client } = get();
    if (!client) return;
    const leave = leaveSources(isDay(pageId));
    if (leave !== true && !(await leave)) return;
    const updated = await client.call('page.rename', { pageId, title });
    const renamed = pageGotAnotherId(get, pageId, updated.id);
    set((state) => ({
      ...renamed,
      activePage:
        state.activePage && state.activePage.id === pageId ? updated : state.activePage,
      activePageId: state.activePageId === pageId ? updated.id : state.activePageId,
      drawingInsertTargetPageId:
        state.drawingInsertTargetPageId === pageId
          ? updated.id
          : state.drawingInsertTargetPageId,
      splitPage:
        state.splitPage && state.splitPage.id === pageId ? updated : state.splitPage,
      splitPageId: state.splitPageId === pageId ? updated.id : state.splitPageId,
      stackedPages: state.stackedPages.map((card) =>
        card.id === pageId
          ? {
              ...card,
              id: updated.id,
              title: updated.title,
              content: updated.content,
              tags: updated.tags ?? card.tags,
              encrypted: updated.encrypted ?? card.encrypted,
            }
          : card,
      ),
    }));
    readNotebookAgain(get, 'a new title');
  },

  movePage: async (pageId, folderId) => {
    const { client, language } = get();
    if (!client) return null;
    const leave = leaveSources(isDay(pageId));
    if (leave !== true && !(await leave)) return null;
    try {
      const updated = await client.call('page.move', { pageId, folderId });
      const renamed = pageGotAnotherId(get, pageId, updated.id);
      set((state) => ({
        ...renamed,
        activePage:
          state.activePage && (state.activePage.id === pageId || state.activePageId === pageId)
            ? updated
            : state.activePage,
        activePageId: state.activePageId === pageId ? updated.id : state.activePageId,
        drawingInsertTargetPageId:
          state.drawingInsertTargetPageId === pageId
            ? updated.id
            : state.drawingInsertTargetPageId,
        splitPage:
          state.splitPage && (state.splitPage.id === pageId || state.splitPageId === pageId)
            ? updated
            : state.splitPage,
        splitPageId: state.splitPageId === pageId ? updated.id : state.splitPageId,
        stackedPages: state.stackedPages.map((card) =>
          card.id === pageId
            ? {
                ...card,
                id: updated.id,
                title: updated.title,
                content: updated.content,
                tags: updated.tags ?? card.tags,
                encrypted: updated.encrypted ?? card.encrypted,
              }
            : card,
        ),
      }));
      await get().refreshCoreData();
      get().pushToast({
        id: `page-move-${Date.now()}`,
        message:
          language === 'pl'
            ? `Przeniesiono „${updated.title}” do ${updated.folderName}`
            : language === 'de'
              ? `„${updated.title}“ nach ${updated.folderName} verschoben`
              : `Moved "${updated.title}" to ${updated.folderName}`,
        tone: 'success',
      });
      return updated;
    } catch (err) {
      get().pushToast({
        id: `page-move-err-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
      return null;
    }
  },

  togglePageFavorite: async (pageId) => {
    const { client } = get();
    if (!client) return;
    const res = await client.call('page.toggleFavorite', { pageId });
    set((state) => ({
      activePage:
        state.activePage && state.activePage.id === pageId
          ? { ...state.activePage, favorite: res.favorite }
          : state.activePage,
      splitPage:
        state.splitPage && state.splitPage.id === pageId
          ? { ...state.splitPage, favorite: res.favorite }
          : state.splitPage,
    }));
    await get().refreshCoreData();
  },

  setPageProperty: async (pageId, key, value, valueType, options) => {
    const { client } = get();
    if (!client) return;
    const res = await client.call('page.setProperty', {
      pageId,
      key,
      value,
      ...(valueType ? { valueType } : {}),
      ...options,
    });
    set((state) => shownProperties(state, pageId, res));
    readNotebookAgain(get, 'a property');
  },

  deletePageProperty: async (pageId, key, baseValue) => {
    const { client } = get();
    if (!client) return;
    const res = await client.call('page.deleteProperty', {
      pageId,
      key,
      ...(baseValue !== undefined ? { baseValue } : {}),
    });
    set((state) => shownProperties(state, pageId, res));
    readNotebookAgain(get, 'a property');
  },

  savePageContent: sentIsSaved(async (pageId, content, title, options) => {
    const { client } = get();
    if (!client) return;
    // The main pane belongs to this save only while no newer navigation has happened and the
    // saved page is still the one shown; checked after every await, since a click elsewhere
    // while the save's answers are on their way must not bring this page back.
    const navTicket = navGuard.watch();
    const stillMain = () => {
      const state = get();
      return (
        navTicket.isCurrent() && (state.activePageId === pageId || state.activePage?.id === pageId)
      );
    };
    const writeAsked = askLock();
    const updated = await client.call('page.write', {
      pageId,
      content,
      title,
      ...(options?.baseContent !== undefined ? { baseContent: options.baseContent } : {}),
      ...(options?.vaultPath !== undefined ? { vaultPath: options.vaultPath } : {}),
    });
    const journalDayAfterWrite = get().journalDays.find((day) => day.pageId === pageId);
    const lockAsked = askLock();
    // The saved page as it is shown: a lock since then took its text off the screen.
    const shownNow = (state: AppState) => withoutLockedText(state, updated, writeAsked);
    const savedCard = (state: AppState, card: AppState['stackedPages'][number]) => {
      if (card.id !== pageId) return card;
      const { id, title: name, content: text, tags, encrypted } = shownNow(state);
      return {
        ...card,
        id,
        title: name,
        content: text,
        tags: tags ?? card.tags,
        encrypted: encrypted ?? card.encrypted,
      };
    };
    // (Written: a caller that hears of a failure saves it again, a new page as a second one.)
    const notRead = (err: unknown) => {
      notebookNotRead('a save of a page', err);
      return null;
    };
    const followUps = stillMain()
      ? await Promise.all([
          client.call('page.backlinks', { pageId: updated.id }).catch(notRead),
          client.call('page.outline', { pageId: updated.id }).catch(notRead),
          client.call('page.richBlocks', { pageId: updated.id }).catch(() => null),
          client.call('stats.summary', { pageId: updated.id }).catch(() => null),
          client.call('encryption.status', { pageId: updated.id }).catch(() => null),
        ] as const)
      : null;
    if (followUps && unlockedSince(get().activePage, updated, lockAsked)) {
      // The save's answer is from the lock, and the user opened the note again while the rest was
      // read: the unlock read what is shown now.
      set(nextWidgetRevisionPatch);
    } else if (followUps && stillMain() && shownNow(get()) !== updated) {
      set((state) => ({
        ...nextWidgetRevisionPatch(state),
        activePage: shownNow(state),
        activePageId: updated.id,
        splitPage: state.splitPage?.id === pageId ? shownNow(state) : state.splitPage,
        stackedPages: state.stackedPages.map((card) => savedCard(state, card)),
      }));
    } else if (followUps && stillMain()) {
      const [backlinks, outline, richBlocks, statsRes, encStatus] = followUps;
      set((state) => ({
        ...nextWidgetRevisionPatch(state),
        activePage: updated,
        activePageId: updated.id,
        activePageBacklinks: backlinks ?? state.activePageBacklinks,
        activePageOutline: outline?.items ?? state.activePageOutline,
        activePageRichBlocks: richBlocks,
        activePageStats: statsRes?.page ?? state.activePageStats,
        vaultStats: statsRes?.vault ?? state.vaultStats,
        // (A lock asks for it again: these passages were read before it.)
        ...(lockedSince(updated.id, writeAsked) ? {} : { activePageEncryption: encStatus }),
        lockStatus: answeredLock(state, lockAsked, encStatus),
        splitPage:
          state.splitPage?.id === pageId ? shownNow(state) : state.splitPage,
        stackedPages: state.stackedPages.map((card) => savedCard(state, card)),
        journalDays: state.journalDays.map((day) =>
          day.pageId === pageId && day === journalDayAfterWrite
            ? dayWithBlocks(day, updated.blocks)
            : day,
        ),
      }));
    } else {
      set((state) => ({
        ...nextWidgetRevisionPatch(state),
        splitPage:
          state.splitPage?.id === pageId ? shownNow(state) : state.splitPage,
        stackedPages: state.stackedPages.map((card) => savedCard(state, card)),
        journalDays: state.journalDays.map((day) =>
          day.pageId === pageId ? dayWithBlocks(day, updated.blocks) : day,
        ),
      }));
    }
  }),

  deletePage: async (pageId) => {
    const { client, vaultPath } = get();
    if (!client) return;
    await client.call('page.delete', { pageId });
    leaveDeletedPages(get, set, vaultPath, [pageId]);
    if (get().activePageId === pageId) {
      const tabsState = await client.call('tabs.state', {});
      set({ tabs: tabsState.tabs, activeTabId: tabsState.activeTabId });
      const activeTab =
        tabsState.tabs.find((tab) => tab.id === tabsState.activeTabId) ?? tabsState.tabs[0];
      const nextTarget = activeTab?.target ?? { destination: 'journal' as const };
      if (!targetIsEnabled(get(), nextTarget)) {
        await reconcileDisabledExtensionState(client, get, set, { alignActiveView: true });
      } else {
        await get().navigate(nextTarget, { openTab: false, recordHistory: false });
      }
    }
    await get().refreshCoreData();
  },

  runEditorCommand: async (pageId, command, onSaved) => {
    const beforeState = get();
    const { client, vaultPath: expectedVaultPath } = beforeState;
    if (!client) return null;

    const prevPage =
      beforeState.activePage?.id === pageId
        ? beforeState.activePage
        : beforeState.splitPage?.id === pageId
          ? beforeState.splitPage
          : null;
    const prevSource = prevPage ? prevPage.content : null;
    const wasUnwritten = prevPage?.unwritten === true;

    editorMutationGuard.invalidate();
    const flight: InFlightEditorCommand = {
      vaultPath: expectedVaultPath ?? '',
      absorbed: false,
    };
    inFlightEditorCommands.push(flight);
    let res: EditorStateResult;
    try {
      res = await client.call('editor.command', { pageId, command });
    } finally {
      const idx = inFlightEditorCommands.indexOf(flight);
      if (idx >= 0) {
        inFlightEditorCommands.splice(idx, 1);
      }
    }
    // Saved after the note's time was over: the answer has none of its text, and none is shown.
    if (res.locked) return res;

    const sourceChanged =
      command.type !== 'toggleBlockFold' &&
      (prevSource === null
        ? true
        : res.source !== prevSource || (wasUnwritten && res.source.length > 0));
    const becameWritten = wasUnwritten && sourceChanged;

    if (!flight.absorbed && sourceChanged && expectedVaultPath) {
      // Tauri response-first IPC ordering: the `vault.changed` event emitted by this
      // `editor.command` may arrive slightly after `invoke('rpc')` resolves. Reserve one
      // short-TTL slot so that self-emitted event does not launch a duplicate `refreshCoreData`.
      pendingOwnEditorEvents.push({
        vaultPath: expectedVaultPath,
        expiresAt: Date.now() + OWN_EDITOR_EVENT_TTL_MS,
      });
    }

    editorMutationGuard.invalidate();
    set((state) => ({
      ...(sourceChanged ? nextWidgetRevisionPatch(state) : {}),
      activePage:
        state.activePage?.id === pageId && !isLockedEncryptedPage(state.activePage)
          ? {
              ...state.activePage,
              mode: res.mode,
              blocks: res.blocks,
              content: res.source,
              ...(becameWritten ? { unwritten: undefined } : {}),
            }
          : state.activePage,
      splitPage:
        state.splitPage?.id === pageId && !isLockedEncryptedPage(state.splitPage)
          ? {
              ...state.splitPage,
              mode: res.mode,
              blocks: res.blocks,
              content: res.source,
              ...(becameWritten ? { unwritten: undefined } : {}),
            }
          : state.splitPage,
      journalDays: state.journalDays.map((day) =>
        day.pageId === pageId ? dayWithBlocks(day, res.blocks) : day,
      ),
    }));
    onSaved?.(res);

    if (!sourceChanged) {
      return res;
    }

    // Coalesce/debounce derived index refreshes (`tree`, `tasks`, `tags`, outline/backlinks/stats)
    // WITHOUT re-fetching `page.read` or `journal.list` so rapid typing/Enter bursts issue one
    // derived refresh pass and never block `editor.command` or replace unchanged `tree`/`tags` refs.
    scheduleDerivedRefresh(client, expectedVaultPath ?? '', pageId, get, set);
    return res;
  },

  captureToToday: async (text) => {
    const { client, journalDays } = get();
    const trimmed = text.trim();
    if (!client || trimmed.length === 0) return;
    const today = journalDays.find((d) => d.isToday) ?? journalDays[0];
    if (!today) return;
    await client.call('editor.command', {
      pageId: today.pageId,
      command: { type: 'appendBlock', text: trimmed },
    });
    // The text is in the note: a caller that hears of a failure keeps it for another try.
    await get()
      .refreshCoreData()
      .catch((err: unknown) => notebookNotRead('a text for today', err));
  },

  quickCapture: async (text) => {
    const { client } = get();
    const trimmed = text.trim();
    if (!client || trimmed.length === 0) return null;
    const captured = await client.call('journal.capture', { text: trimmed });
    // (Saved: another try would write it twice.)
    await get()
      .refreshCoreData()
      .catch((err: unknown) => notebookNotRead('a quick capture', err));
    return captured;
  },

  loadTasks: async (filter, query, extra) => {
    const { client, taskFilter, taskListParams } = get();
    if (!client) return;
    const nextFilter = filter ?? taskFilter;
    const mergedParams: TasksListParams = extra
      ? {
          ...taskListParams,
          ...extra,
          filter: nextFilter,
          ...(query !== undefined ? { query } : {}),
        }
      : {
          ...taskListParams,
          filter: nextFilter,
          ...(query !== undefined ? { query } : {}),
        };
    const ticket = tasksLoadGuard.begin();
    // The filter asked for is the one in force from now on: the next request builds on it, and
    // the sections that come back are those of the latest request only.
    set({ taskFilter: nextFilter, taskListParams: mergedParams });
    let res: TasksListResult;
    try {
      res = await client.call('tasks.list', mergedParams);
    } catch (error) {
      if (!ticket.isCurrent()) return;
      throw error;
    }
    if (!ticket.isCurrent()) return;
    set(taskListState(res, 'type:tasks status:open'));
  },

  toggleTask: async (taskId, done) => {
    const { client } = get();
    if (!client) return;
    await client.call('tasks.toggle', { taskId, ...(done !== undefined ? { done } : {}) });
    set((state) => nextWidgetRevisionPatch(state));
    await relistTasks(client, get, set);
    await get().refreshCoreData();
  },

  updateTask: async (params) => {
    const { client } = get();
    if (!client) return null;
    const updated = await client.call('tasks.update', params);
    set((state) => nextWidgetRevisionPatch(state));
    await relistTasks(client, get, set);
    await get().refreshCoreData();
    return updated.task;
  },

  getTasksTimeSummary: async (params = {}) => {
    const { client, taskListParams } = get();
    if (!client) return null;
    return client.call('tasks.timeSummary', {
      filter: taskListParams.filter,
      query: taskListParams.query,
      statuses: taskListParams.statuses,
      priorities: taskListParams.priorities,
      tags: taskListParams.tags,
      pages: taskListParams.pages,
      ...params,
    });
  },

  loadSavedTaskQueries: async () => {
    const { client } = get();
    if (!client) return;
    const res = await client.call('tasks.savedQueries', {});
    set({ savedTaskQueries: res.queries });
  },

  saveTaskQuery: async (params) => {
    const { client } = get();
    if (!client) return get().savedTaskQueries;
    const res = await client.call('tasks.saveQuery', params);
    set({ savedTaskQueries: res.queries });
    return res.queries;
  },

  deleteTaskQuery: async (id) => {
    const { client } = get();
    if (!client) return;
    const res = await client.call('tasks.deleteQuery', { id });
    set({ savedTaskQueries: res.queries });
  },

  addTask: async (text, due = 'today', reminder, opts) => {
    const { client } = get();
    const trimmed = text.trim();
    if (!client || trimmed.length === 0) return;
    const trimmedReminder = reminder?.trim();
    await client.call('tasks.add', {
      text: trimmed,
      due,
      ...(trimmedReminder ? { reminder: trimmedReminder } : {}),
      ...(opts?.alarm ? { alarm: true } : {}),
      ...(opts?.journalDate ? { journalDate: opts.journalDate } : {}),
      ...(opts?.pageId ? { pageId: opts.pageId } : {}),
    });
    set((state) => nextWidgetRevisionPatch(state));
    // (Added: another try would write it twice.)
    try {
      await relistTasks(client, get, set);
      await get().refreshCoreData();
    } catch (err) {
      notebookNotRead('a new task', err);
    }
  },

  loadCalendar: async (start, end, view = 'month') => {
    const { client, vaultPath: expectedVaultPath } = get();
    if (!client) return;
    const calTicket = calendarLoadGuard.begin();
    const res = await client.call('calendar.range', { start, end, view });
    if (!calTicket.isCurrent() || get().vaultPath !== expectedVaultPath) return;
    set({
      calendarItems: res.items,
      calendarToday: res.today,
      calendarRange: { start, end, view },
    });
    if (isTauriRuntime()) {
      const ext = await caldavListEvents(start, end);
      if (!calTicket.isCurrent() || get().vaultPath !== expectedVaultPath) return;
      set({
        externalCalendarEvents: ext.events,
        externalCalendarSummaries: ext.calendars,
      });
    }
  },

  loadExternalCalendarEvents: async (fromDate, toDate) => {
    if (!isTauriRuntime()) {
      set({ externalCalendarEvents: [], externalCalendarSummaries: [] });
      return;
    }
    const ext = await caldavListEvents(fromDate, toDate);
    set({
      externalCalendarEvents: ext.events,
      externalCalendarSummaries: ext.calendars,
    });
  },

  loadCaldavConfig: async () => {
    const cfg = await caldavGetConfig();
    set({ caldavConfig: cfg });
  },

  setCaldavConfig: (config) => set({ caldavConfig: config }),

  syncCaldavNow: async () => {
    set({ caldavSyncing: true, caldavLastSyncError: '' });
    try {
      const result = await caldavSyncNow();
      const updatedCfg = await caldavGetConfig();
      set({
        caldavConfig: updatedCfg,
        caldavLastSyncError: result.ok ? '' : caldavSyncResultText(result, get().language),
      });
      if (result.ok) {
        await relistExternalEvents(get, set);
        await get().loadTasks();
        await get().refreshCoreData();
      }
      return result;
    } catch (err) {
      const msg = normalizeRpcError(err).message;
      set({ caldavLastSyncError: msg });
      throw err;
    } finally {
      set({ caldavSyncing: false });
    }
  },

  createCaldavEvent: async (payload) => {
    const result = await caldavCreateEvent(payload);
    if (result.ok) {
      resyncAndroidCalendarAlarms(get);
      await relistExternalEvents(get, set);
    }
    return result;
  },

  updateCaldavEvent: async (payload) => {
    const result = await caldavUpdateEvent(payload);
    if (result.ok) {
      resyncAndroidCalendarAlarms(get);
      await relistExternalEvents(get, set);
    }
    return result;
  },

  deleteCaldavEvent: async (payload) => {
    const result = await caldavDeleteEvent(payload);
    if (result.ok) {
      resyncAndroidCalendarAlarms(get);
      await relistExternalEvents(get, set);
    }
    return result;
  },

  rsvpCaldavEvent: async (payload) => {
    const result = await caldavRsvpEvent(payload);
    if (result.ok) await relistExternalEvents(get, set);
    return result;
  },

  setSelectedCalendarDate: (date) => {
    calendarPickGuard.invalidate();
    set({ selectedCalendarDate: date });
  },

  runSearch: async (query, semantic, opts) => {
    const { client, searchSemantic } = get();
    if (!client) return;
    // Every call, a cleared query included, supersedes the queries still on their way.
    const ticket = searchGuard.begin();
    const nextSemantic = semantic ?? searchSemantic;
    set({ searchQuery: query, searchSemantic: nextSemantic });
    if (query.trim().length === 0) {
      set({
        searchResults: [],
        searchExplain: null,
        searchError: null,
        searchAttachmentsPending: 0,
      });
      return;
    }
    let res: SearchQueryResult;
    try {
      res = await client.call('search.query', {
        query,
        semantic: nextSemantic,
        ...(opts?.caseSensitive !== undefined ? { caseSensitive: opts.caseSensitive } : {}),
        ...(opts?.regex !== undefined ? { regex: opts.regex } : {}),
        ...(opts?.sort ? { sort: opts.sort } : {}),
      });
    } catch (error) {
      if (!ticket.isCurrent()) return;
      const rpcErr = normalizeRpcError(error);
      set({
        searchResults: [],
        searchExplain: null,
        searchAttachmentsPending: 0,
        searchError: rpcErr.message,
      });
      if (rpcErr.code === 'invalid_params') return;
      throw error;
    }
    if (!ticket.isCurrent()) return;
    set({
      searchResults: res.results,
      searchExplain: res.explain ?? null,
      searchError: null,
      searchAttachmentsPending: res.attachmentsPending ?? 0,
    });
  },

  runCommand: async (commandId, argument) => {
    const { client } = get();
    if (!client) return;
    // A command or a view of an extension (`ext.<extension>.<command>`, `extview.…`): what the
    // palette offers now runs it, as a shortcut given to it in Settings does.
    if (commandId.startsWith('ext.') || commandId.startsWith('extview.')) {
      const { extensionOverlay, extensions, restrictedMode } = get();
      const target = resolveExtensionPaletteId(commandId, {
        overlay: extensionOverlay,
        extensions,
        restrictedMode,
      });
      if (target?.kind === 'command') {
        await get().runExtensionCommand(target.extensionId, target.commandId);
      } else if (target?.kind === 'view') {
        await get().navigate({
          destination: 'extension',
          extensionId: target.extensionId,
          viewId: target.viewId,
        });
      } else {
        get().pushToast({
          id: `ext-missing-${Date.now()}`,
          message: translate(get().language, 'extCommandNotOffered', { id: commandId }),
          tone: 'warning',
        });
      }
      return;
    }
    if (commandId === 'toggle-focus') {
      get().toggleFocusMode();
      set({ paletteOpen: false });
      return;
    }
    if (commandId === 'sync-now') {
      set({ paletteOpen: false });
      await get().triggerSync();
      return;
    }
    if (commandId === 'show-shortcuts') {
      get().setShortcutsOpen(true);
      return;
    }
    if (commandId === 'resolve-conflicts') {
      void get().loadConflicts();
      get().setConflictModalOpen(true);
      return;
    }
    if (commandId === 'switch-vault') {
      get().setVaultSwitcherOpen(true);
      return;
    }
    if (commandId === 'new-folder') {
      const trimmedArg = argument?.trim();
      set({ paletteOpen: false });
      if (trimmedArg) {
        await get().createFolder(trimmedArg);
      } else {
        get().setFolderModal({ mode: 'create-folder' });
      }
      return;
    }
    if (commandId === 'move-page') {
      const pageId = get().activePageId ?? get().activePage?.id ?? null;
      set({ paletteOpen: false });
      if (pageId) {
        get().setFolderModal({ mode: 'move-page', pageId });
      } else {
        const lang = get().language;
        get().pushToast({
          id: `move-page-none-${Date.now()}`,
          message:
            lang === 'pl'
              ? 'Otwórz stronę, aby przenieść ją do folderu'
              : lang === 'de'
                ? 'Öffne zuerst eine Seite, um sie zu verschieben'
                : 'Open a page first to move it into a folder',
          tone: 'neutral',
        });
      }
      return;
    }
    if (commandId === 'new-tab') {
      const res = await client.call('commands.run', { commandId, argument });
      const [cmdList, tabsState] = await Promise.all([
        client.call('commands.list', {}),
        client.call('tabs.state', {}),
      ]);
      set({
        commands: cmdList.commands,
        recentCommandIds: cmdList.recentIds,
        tabs: tabsState.tabs,
        activeTabId: tabsState.activeTabId,
        paletteOpen: false,
      });
      if (res.navigate) {
        await get().navigate(res.navigate, { openTab: true, newTab: true });
      }
      return;
    }
    if (commandId === 'open-docs' || commandId === 'toggle-docs') {
      set({ paletteOpen: false });
      await get().toggleDocsVault();
      return;
    }
    if (commandId === 'open-weekly') {
      set({ paletteOpen: false });
      await get().openPeriodicNote('weekly');
      return;
    }
    if (commandId === 'open-monthly') {
      set({ paletteOpen: false });
      await get().openPeriodicNote('monthly');
      return;
    }
    if (commandId === 'global-replace') {
      get().setGlobalReplaceOpen(true);
      return;
    }
    if (commandId === 'lock-vault') {
      set({
        paletteOpen: false,
        switcherOpen: false,
        shortcutsOpen: false,
        componentGalleryOpen: false,
        conflictModalOpen: false,
        vaultSwitcherOpen: false,
        globalReplaceOpen: false,
        notificationsOpen: false,
        themePagesModalOpen: false,
      });
      await get().lockVault();
      return;
    }
    if (commandId === 'open-notifications') {
      void get().loadNotifications();
      get().setNotificationsOpen(true);
      return;
    }
    // A command that leads somewhere is told twice by the shell: in a `navigate` event (for
    // whoever ran it — an extension, an automation, the remote control) and in its answer.
    // One navigation is enough: the event's, when it came while the command ran; else the
    // answer's — and at once, before anything else is asked of the shell. Done after the list
    // of commands was read anew, it came late and threw the view back from where the user had
    // gone meanwhile.
    const eventsBefore = lastNavigateEvent.count;
    const res = await client.call('commands.run', { commandId, argument });
    if (res.navigate) {
      const toldByEvent =
        lastNavigateEvent.count !== eventsBefore &&
        lastNavigateEvent.target === JSON.stringify(res.navigate);
      if (!toldByEvent) {
        await get().navigate(res.navigate);
      }
    }
    const cmdList = await client.call('commands.list', {});
    set({
      commands: cmdList.commands,
      recentCommandIds: cmdList.recentIds,
      paletteOpen: false,
    });
  },

  triggerSync: async () => {
    const { client, language } = get();
    if (!client) return;

    const cfg = await getSyncConfig();
    if (cfg.provider !== 'local') {
      set((state) => ({
        syncStatus: { ...state.syncStatus, state: 'syncing' },
      }));
      try {
        const res = await runNativeSync();
        set((state) => ({
          syncStatus: normalizeSyncStatus({
            state: res.state,
            provider: res.provider,
            lastSyncedAt: res.lastSyncedAt,
            conflictCount: res.conflicts,
          }),
          syncRecoveryKey: res.recoveryKey ?? state.syncRecoveryKey,
          syncProgress: null,
          syncPendingDeletions: res.needsConfirmation ? (res.pendingDeletions ?? []) : [],
          syncDeletionGuardOpen: res.needsConfirmation ? true : state.syncDeletionGuardOpen,
        }));

        if (res.needsConfirmation) {
          get().pushToast({
            id: `sync-guard-${Date.now()}`,
            message: translatePlural(language, 'settingsSyncGuardBanner', (res.pendingDeletions ?? []).length),
            tone: 'warning',
          });
        } else if (!res.ok) {
          get().pushToast({
            id: `sync-${Date.now()}`,
            message: translate(language, 'syncToastFailed', {
              message: res.message || 'Unknown error',
            }),
            tone: 'danger',
          });
        } else if (res.conflicts > 0) {
          get().pushToast({
            id: `sync-${Date.now()}`,
            message: translatePlural(language, 'syncToastConflict', res.conflicts, {
              uploaded: res.uploaded,
              downloaded: res.downloaded,
              merged: res.merged,
            }),
            tone: 'warning',
          });
        } else if (res.uploaded + res.downloaded + res.deleted + res.merged === 0) {
          get().pushToast({
            id: `sync-${Date.now()}`,
            message: translate(language, 'syncToastUpToDate'),
            tone: 'success',
          });
        } else {
          get().pushToast({
            id: `sync-${Date.now()}`,
            message: translate(language, 'syncToastCompleted', {
              uploaded: res.uploaded,
              downloaded: res.downloaded,
              merged: res.merged,
              deleted: res.deleted,
            }),
            tone: 'success',
          });
        }

        await Promise.all([
          get().refreshCoreData(),
          get().loadConflicts(),
          get().loadSyncHistory(),
        ]);
      } catch (err) {
        set((state) => ({
          syncStatus: { ...state.syncStatus, state: 'offline' },
          syncProgress: null,
        }));
        get().pushToast({
          id: `sync-error-${Date.now()}`,
          message: translate(language, 'syncToastFailed', {
            message: normalizeRpcError(err).message,
          }),
          tone: 'danger',
        });
      }
      return;
    }

    const status = await client.call('sync.trigger', {});
    set({ syncStatus: normalizeSyncStatus(status) });
  },

  cancelSync: async () => {
    const { language } = get();
    await syncCancel();
    get().pushToast({
      id: `sync-cancel-${Date.now()}`,
      message: translate(language, 'settingsSyncCancelledToast'),
      tone: 'neutral',
    });
  },

  setSyncProgress: (progress) => set({ syncProgress: progress }),

  setSyncDeletionGuardOpen: (open) => set({ syncDeletionGuardOpen: open }),

  loadSyncPendingDeletions: async () => {
    const items = await syncGetPendingDeletions();
    set({ syncPendingDeletions: items });
  },

  resolveSyncDeletionGuard: async (decision) => {
    const { language, syncPendingDeletions } = get();
    if (decision === 'cancel') {
      // The modal closes and the held-back list is dropped whether or not the backend call works.
      try {
        await syncResolveDeletionGuard('cancel');
      } catch (err) {
        get().pushToast({
          id: `sync-guard-cancel-ex-${Date.now()}`,
          message: translate(language, 'syncToastFailed', {
            message: normalizeRpcError(err).message,
          }),
          tone: 'danger',
        });
      } finally {
        set({ syncDeletionGuardOpen: false, syncPendingDeletions: [] });
      }
      return;
    }
    const prevCount = syncPendingDeletions.length;
    set((state) => ({
      syncDeletionGuardOpen: false,
      syncStatus: { ...state.syncStatus, state: 'syncing' },
    }));
    try {
      const res = await syncResolveDeletionGuard(
        decision,
        decision === 'allow' ? syncPendingDeletions : undefined,
      );
      set((state) => ({
        syncStatus: normalizeSyncStatus({
          state: res.state,
          provider: res.provider,
          lastSyncedAt: res.lastSyncedAt,
          conflictCount: res.conflicts,
        }),
        syncProgress: null,
        syncPendingDeletions: res.needsConfirmation ? (res.pendingDeletions ?? []) : [],
        syncDeletionGuardOpen: Boolean(res.needsConfirmation),
        syncRecoveryKey: res.recoveryKey ?? state.syncRecoveryKey,
      }));
      if (res.ok) {
        get().pushToast({
          id: `sync-guard-done-${Date.now()}`,
          message:
            decision === 'keep'
              ? translate(language, 'settingsSyncGuardKeptToast')
              : translatePlural(language, 'settingsSyncGuardAllowedToast', res.deleted || prevCount),
          tone: 'success',
        });
      } else if (decision === 'allow' && res.needsConfirmation) {
        get().pushToast({
          id: `sync-guard-changed-${Date.now()}`,
          message: translate(language, 'settingsSyncGuardListChangedToast'),
          tone: 'warning',
        });
      } else if (!res.needsConfirmation) {
        get().pushToast({
          id: `sync-guard-err-${Date.now()}`,
          message: translate(language, 'syncToastFailed', {
            message: res.message || 'Unknown error',
          }),
          tone: 'danger',
        });
      }
      await Promise.all([get().refreshCoreData(), get().loadConflicts(), get().loadSyncHistory()]);
    } catch (err) {
      set((state) => ({
        syncStatus: { ...state.syncStatus, state: 'offline' },
        syncProgress: null,
      }));
      get().pushToast({
        id: `sync-guard-ex-${Date.now()}`,
        message: translate(language, 'syncToastFailed', {
          message: normalizeRpcError(err).message,
        }),
        tone: 'danger',
      });
    }
  },

  loadSyncHistory: async (limit = 50) => {
    const runs = await syncGetHistory(limit);
    set({ syncHistory: runs });
  },

  clearSyncHistory: async () => {
    await syncClearHistory();
    set({ syncHistory: [] });
  },

  loadSyncKeychainStatus: async () => {
    const status = await syncKeychainStatus();
    set({ syncKeychain: status });
  },

  dismissSyncRecoveryKey: () => set({ syncRecoveryKey: null }),

  selectAgentThread: (threadId) => set({ activeThreadId: threadId }),
  setActiveProjectFilter: (project) => set({ activeProjectFilter: project }),

  loadAiConfig: async () => {
    const ticket = aiConfigLoadGuard.begin();
    set({ aiConfigLoading: true });
    try {
      const cfg = await getAiConfig();
      if (!ticket.isCurrent()) return;
      set({ aiConfig: cfg, aiConfigLoading: false, aiConfigHydrated: true });
    } catch (err) {
      if (ticket.isCurrent()) {
        set({ aiConfigLoading: false, aiConfigHydrated: true });
      }
      throw err;
    }
  },

  setAiConfig: (config) => {
    aiConfigLoadGuard.invalidate();
    set({ aiConfig: config, aiConfigLoading: false, aiConfigHydrated: true });
  },

  loadAutomations: async () => {
    if (!isTauriRuntime()) {
      set({
        scheduledRules: [],
        scheduledDueCount: 0,
        webhookState: { ...DEFAULT_WEBHOOK_LIST, hooks: [] },
      });
      return;
    }
    const [schedules, webhooks] = await Promise.all([scheduleList(), webhookList()]);
    set({
      scheduledRules: schedules.rules,
      scheduledDueCount: schedules.dueCount,
      webhookState: webhooks,
    });
  },

  setScheduledList: (list) =>
    set({
      scheduledRules: list.rules,
      scheduledDueCount: list.dueCount,
    }),

  setWebhookState: (state) => set({ webhookState: state }),

  openSettingsSection: async (section) => {
    set({
      preferredSettingsSection: section,
      settingsMobileSection: section,
      settingsSearchOpen: false,
    });
    await get().navigate({ destination: 'settings' });
  },

  clearPreferredSettingsSection: () => set({ preferredSettingsSection: null }),

  setSettingsMobileSection: (section) => set({ settingsMobileSection: section }),

  setSettingsSearchOpen: (open) => set({ settingsSearchOpen: open }),

  openGymShortcut: async () => {
    await get().navigate({ destination: 'gym' });
  },

  clearPreferredExtensionId: () => set({ preferredExtensionId: null }),

  clearAcpSetupNotice: () => set({ acpSetupNotice: null }),

  sendAgentMessage: async (params) => {
    const { openedAtSend = openConversation() } = params;
    const { client, language, vaultPath: notebook } = get();
    if (!client) return;
    // (What is written to a file from here on goes into the notebook that is open by then.)
    const stayInNotebook = () => {
      if (get().vaultPath !== notebook) throw new Error(translate(get().language, 'notebookNotOpen'));
    };

    const trimmedMessage = params.message?.trim() ?? '';
    if (trimmedMessage.length > 0 && !params.approvalDecision) {
      if (isAcpTransportAvailable()) {
        const existingThread = params.threadId
          ? get().agentThreads.find((th) => th.id === params.threadId) ?? null
          : null;
        const effectiveProject = params.project ?? existingThread?.project;
        const effectiveMode = params.mode ?? existingThread?.mode;
        const effectiveModel = params.model ?? existingThread?.model;
        const effectiveAgentId = params.agentId ?? existingThread?.acpAgentId;
        const effectiveNotesAccess = params.notesAccess ?? existingThread?.notesAccess;
        const effectiveEnvMode = params.envMode ?? existingThread?.envMode;
        const effectiveTargetDeviceId = params.targetDeviceId ?? existingThread?.targetDeviceId;

        let targetSessionId: string | null = null;
        let onAcpEvent: ((ev: AcpEventDto) => void) | null = null;
        const earlyEvents: AcpEventDto[] = [];
        const unsubAcp = await subscribeAcpEvents((ev) => {
          if (!targetSessionId || !onAcpEvent) {
            earlyEvents.push(ev);
            return;
          }
          onAcpEvent(ev);
        });

        let acpRouted: AcpThreadSendResultDto;
        try {
          acpRouted = await acpThreadSend({
            ...(params.threadId ? { threadId: params.threadId } : {}),
            prompt: trimmedMessage,
            ...(effectiveProject ? { project: effectiveProject } : {}),
            ...(effectiveMode ? { mode: effectiveMode } : {}),
            ...(effectiveModel ? { model: effectiveModel } : {}),
            ...(effectiveAgentId ? { agentId: effectiveAgentId } : {}),
            ...(typeof effectiveNotesAccess === 'boolean'
              ? { notesAccess: effectiveNotesAccess }
              : {}),
            ...(effectiveEnvMode ? { envMode: effectiveEnvMode } : {}),
            ...(params.baseBranch ? { baseBranch: params.baseBranch } : {}),
            ...(effectiveTargetDeviceId ? { targetDeviceId: effectiveTargetDeviceId } : {}),
            ...(params.deliveryMode ? { deliveryMode: params.deliveryMode } : {}),
            ...(params.sessionOptions && Object.keys(params.sessionOptions).length > 0
              ? { sessionOptions: params.sessionOptions }
              : {}),
          });
        } catch (err) {
          unsubAcp();
          throw err;
        }

        const delivery = acpRouted.deliveryId ? acpMessageDelivery(acpRouted.deliveryId) : null;
        if (acpRouted.routed && acpRouted.queued) {
          unsubAcp();
          if (delivery && acpRouted.threadId) {
            giveBackToThread(get, notebook, acpRouted.threadId, trimmedMessage, delivery);
          }
          set({ acpSetupNotice: null });
          const ticket = agentsListOrder.begin();
          void client
            .call('agents.list', {})
            .then((refreshed) => {
              if (!ticket.take()) return;
              set({
                agentThreads: refreshed.threads,
                agentDevices: refreshed.devices,
                waitingAgentsCount: refreshed.waitingCount,
                runningAgentsCount: Math.max(
                  refreshed.runningCount,
                  get().activeAiStream ? 1 : 0,
                ),
              });
            })
            .catch(() => {});
          get().pushToast({
            id: `acp-queued-${Date.now()}`,
            message: defaultAcpQueuedToast(
              get().language,
              acpRouted.agentName || acpRouted.agentId,
            ),
            tone: 'neutral',
          });
          return;
        }

        if (acpRouted.routed && acpRouted.sessionId) {
          await startAcpTurnStream({
            get,
            set,
            acpRouted: { ...acpRouted, sessionId: acpRouted.sessionId },
            trimmedMessage,
            knownMessageIds: new Set(existingThread?.messages.map((msg) => msg.id)),
            notebook,
            openedAtSend,
            onThread: params.onThread,
            fallbackThreadId: params.threadId,
            effectiveProject,
            effectiveMode,
            effectiveModel,
            explicitAgentId: effectiveAgentId,
            explicitNotesAccess: effectiveNotesAccess,
            explicitEnvMode: effectiveEnvMode,
            explicitTargetDeviceId: effectiveTargetDeviceId,
            delivery,
            unsubAcp,
            earlyEvents,
            bindSubscription: (sid, handler) => {
              targetSessionId = sid;
              onAcpEvent = handler;
            },
          });
          const outcome = await delivery;
          if (outcome?.givenBack) throw new Error(outcome.reason);
          if (outcome?.reason) {
            // (Its thread keeps it, and says the same.)
            const id = `agents-not-sent-${acpRouted.threadId ?? params.threadId}`;
            get().pushToast({ id, message: outcome.reason, tone: 'danger' });
          }
          return;
        }

        unsubAcp();

        if (acpRouted.needsAcpSetup || params.agentId) {
          const reason = defaultAcpSetupMessage(get().language, acpRouted.setupReason);
          set({ acpSetupNotice: reason });
          get().pushToast({
            id: `acp-setup-${Date.now()}`,
            message: reason,
            tone: 'warning',
          });
          throw new Error(reason);
        }
      }

      const aiCfg = await getAiConfig();
      aiConfigLoadGuard.invalidate();
      set({ aiConfig: aiCfg, aiConfigLoading: false, aiConfigHydrated: true });
      stayInNotebook();
      if (aiCfg.provider !== 'none') {
        const now = new Date();
        const timestamp = `${pad2(now.getHours())}:${pad2(now.getMinutes())}`;
        const activeModelLabel =
          params.model ||
          aiCfg.effectiveModel ||
          aiCfg.model ||
          (aiCfg.provider === 'anthropic'
            ? 'Anthropic'
            : aiCfg.provider === 'local'
              ? 'Local'
              : 'OpenAI');
        const userMessageId = `ai-user-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
        const userMessage = {
          id: userMessageId,
          role: 'user' as const,
          text: trimmedMessage,
          timestamp,
        };

        const existingThreads = get().agentThreads;
        const targetIndex = params.threadId
          ? existingThreads.findIndex((th) => th.id === params.threadId)
          : -1;
        let targetThreadId: string;
        let targetMode: AgentMode;
        let threadHistory: AiChatMessageInput[];
        let workingThreads: AgentThread[];

        if (targetIndex >= 0) {
          const existing = existingThreads[targetIndex]!;
          targetThreadId = existing.id;
          targetMode = params.mode ?? existing.mode;
          const nextMessages = [...existing.messages, userMessage];
          threadHistory = nextMessages
            .filter((m) => m.text.trim().length > 0)
            .map((m) => ({ role: m.role, text: m.text }));
          const updatedThread: AgentThread = {
            ...existing,
            model: activeModelLabel,
            mode: targetMode,
            state: 'working',
            updatedAgo: timestamp,
            unread: false,
            messages: nextMessages,
          };
          workingThreads = existingThreads.map((th, idx) =>
            idx === targetIndex ? updatedThread : th,
          );
        } else {
          targetThreadId =
            params.threadId || `ai-thread-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`;
          targetMode = params.mode ?? 'notes';
          threadHistory = [{ role: 'user', text: trimmedMessage }];
          const createdThread: AgentThread = {
            id: targetThreadId,
            title:
              trimmedMessage.length > 48
                ? `${trimmedMessage.slice(0, 48).trimEnd()}…`
                : trimmedMessage,
            project: params.project ?? translate(language, 'agentsUnifiedSectionNotes'),
            model: activeModelLabel,
            mode: targetMode,
            state: 'working',
            updatedAgo: timestamp,
            updatedAtMs: Date.now(),
            unread: false,
            changedFilesCount: 0,
            messages: [userMessage],
          };
          workingThreads = [createdThread, ...existingThreads];
        }

        answeredThreadIds.add(targetThreadId);
        set({
          ...openedThread(openedAtSend, targetThreadId),
          agentThreads: workingThreads,
          runningAgentsCount: workingThreads.filter((th) => th.state === 'working').length,
        });
        params.onThread?.(targetThreadId, true);

        const activePageId = get().activePageId ?? get().activePage?.id ?? undefined;
        const streamId = `stream-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
        const replyMessageId = `ai-assistant-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
        const startedAtMs = Date.now();

        set({
          activeAiStream: {
            streamId,
            threadId: targetThreadId,
            messageId: replyMessageId,
            status: 'connecting',
            text: '',
            thinking: '',
            toolSteps: [],
            proposedChanges: [],
            drawings: [],
            startedAtMs,
          },
        });

        const unsubStream = subscribeAiStream((ev) => {
          if (ev.streamId !== streamId) return;
          set((state) => {
            const cur = state.activeAiStream;
            if (!cur || cur.streamId !== streamId) return {};
            const nowMs = Date.now();
            switch (ev.kind) {
              case 'delta':
                return {
                  activeAiStream: {
                    ...cur,
                    status: 'streaming',
                    text: cur.text + (ev.text ?? ''),
                  },
                };
              case 'thinking':
                return {
                  activeAiStream: {
                    ...cur,
                    status: 'streaming',
                    thinking: cur.thinking + (ev.thinking ?? ''),
                  },
                };
              case 'tool_call':
                return {
                  activeAiStream: {
                    ...cur,
                    status: 'tool',
                    toolSteps: [
                      ...cur.toolSteps,
                      {
                        id: `step-${cur.toolSteps.length + 1}`,
                        toolName: ev.toolName ?? 'tool',
                        summary: ev.toolSummary ?? ev.toolName ?? 'Running…',
                        status: 'running',
                        startedAtMs: nowMs,
                      },
                    ],
                  },
                };
              case 'tool_result': {
                const steps = [...cur.toolSteps];
                for (let i = steps.length - 1; i >= 0; i -= 1) {
                  if (steps[i]!.status === 'running') {
                    steps[i] = {
                      ...steps[i]!,
                      status: ev.error ? 'failed' : 'done',
                      summary: ev.toolSummary || steps[i]!.summary,
                      finishedAtMs: nowMs,
                    };
                    break;
                  }
                }
                return {
                  activeAiStream: {
                    ...cur,
                    status: 'streaming',
                    toolSteps: steps,
                  },
                };
              }
              case 'proposal':
                return ev.proposal
                  ? {
                      activeAiStream: {
                        ...cur,
                        proposedChanges: [...cur.proposedChanges, ev.proposal],
                      },
                    }
                  : {};
              case 'question':
                return ev.question
                  ? {
                      activeAiStream: {
                        ...cur,
                        question: ev.question,
                      },
                    }
                  : {};
              case 'drawing':
                return ev.drawing
                  ? {
                      activeAiStream: {
                        ...cur,
                        drawings: [...cur.drawings, ev.drawing],
                      },
                    }
                  : {};
              case 'error':
                return {
                  activeAiStream: {
                    ...cur,
                    status: 'error',
                    error: ev.error ?? 'Stream interrupted',
                  },
                };
              default:
                return {};
            }
          });
        });

        let res: AiStreamFinalResultDto;
        try {
          res = await aiSendMessageStream({
            streamId,
            threadId: targetThreadId,
            messages: threadHistory,
            activePageId,
            mode: targetMode,
            ...(params.model ? { model: params.model } : {}),
            enableTools: true,
          });
        } catch (err) {
          res = {
            ok: false,
            streamId,
            text: '',
            thinking: '',
            model: activeModelLabel,
            inputTokens: 0,
            outputTokens: 0,
            workLog: activeModelLabel,
            proposedChanges: [],
            drawings: [],
            error: normalizeRpcError(err).message,
          };
        } finally {
          unsubStream();
        }

        const replyTime = new Date();
        const replyTimestamp = `${pad2(replyTime.getHours())}:${pad2(replyTime.getMinutes())}`;
        const activeStream = get().activeAiStream;
        const streamSnapshot = activeStream?.streamId === streamId ? activeStream : null;
        const wasStopped = streamSnapshot?.status === 'stopped';
        if (streamSnapshot) set({ activeAiStream: null });
        try {
          stayInNotebook();
        } catch (err) {
          answeredThreadIds.delete(targetThreadId);
          throw err;
        }

        const answered = res.ok || (wasStopped && Boolean(res.text || streamSnapshot?.text));
        const errMsg = res.error || streamSnapshot?.error || 'Unknown AI provider error';

        if (!answered) {
          get().pushToast({
            id: `ai-error-${Date.now()}`,
            message: translate(language, 'agentsAiErrorToast', { message: errMsg }),
            tone: 'danger',
          });
        }

        // Keep and persist every turn — including failures before any token arrived — so
        // follow-up turns and thread reloads never wipe the user's question or error reply.
        const resolvedModel = res.model || activeModelLabel;
        const tokenSuffix =
          res.inputTokens > 0 || res.outputTokens > 0
            ? ` · ${res.inputTokens} in / ${res.outputTokens} out`
            : '';
        const replyText = res.text.trim() ? res.text : streamSnapshot?.text || '';
        const finalText = answered ? replyText : failedAiReplyText(language, replyText, errMsg);
        const finalState: AgentThread['state'] = answered ? 'idle' : 'failed';
        const streamedThinking = res.thinking.trim()
          ? res.thinking
          : streamSnapshot?.thinking ?? '';
        const finalThinking = streamedThinking.trim() ? streamedThinking : undefined;
        const finalWorkLog = res.workLog || `${resolvedModel}${tokenSuffix}`;
        const streamStatusByChangeId = new Map<string, AgentProposedChange['status']>();
        for (const sc of streamSnapshot?.proposedChanges ?? []) {
          if (sc.status && sc.status !== 'pending') {
            streamStatusByChangeId.set(sc.id, sc.status);
          }
        }
        const rawProposals =
          res.proposedChanges.length > 0
            ? res.proposedChanges
            : streamSnapshot?.proposedChanges ?? [];
        const finalProposals = rawProposals.map((c) => {
          const decided = streamStatusByChangeId.get(c.id);
          return decided ? { ...c, status: decided } : c;
        });
        const finalQuestion = res.question ?? streamSnapshot?.question;
        const finalDrawings =
          res.drawings.length > 0 ? res.drawings : streamSnapshot?.drawings ?? [];
        const changedFiles = finalProposals.map((c) => c.pageId);

        const assistantMessage = {
          id: replyMessageId,
          role: 'assistant' as const,
          text: finalText,
          timestamp: replyTimestamp,
          ...(finalThinking ? { thinking: finalThinking } : {}),
          workLog: finalWorkLog,
          ...(changedFiles.length > 0 ? { changedFiles } : {}),
          ...(finalProposals.length > 0 ? { proposedChanges: finalProposals } : {}),
          ...(finalQuestion ? { question: finalQuestion } : {}),
          ...(finalDrawings.length > 0 ? { drawings: finalDrawings } : {}),
        };

        set((state) => {
          const nextThreads = state.agentThreads.map((th) =>
            th.id === targetThreadId
              ? {
                  ...th,
                  model: resolvedModel,
                  state: finalState,
                  updatedAgo: replyTimestamp,
                  changedFilesCount: changedFiles.length || th.changedFilesCount,
                  messages: [...th.messages, assistantMessage],
                }
              : th,
          );
          return {
            agentThreads: nextThreads,
            runningAgentsCount: nextThreads.filter((th) => th.state === 'working').length,
          };
        });

        // Persist the turn (completed, partial, or empty failure) into
        // `<vault>/.brulion/chats/<threadId>.json`
        try {
          const persisted = await client.call('agents.recordTurn', {
            threadId: targetThreadId,
            title: workingThreads.find((th) => th.id === targetThreadId)?.title,
            project: params.project ?? translate(language, 'agentsUnifiedSectionNotes'),
            model: resolvedModel,
            mode: targetMode,
            userMessage: trimmedMessage,
            assistantMessage: finalText,
            ...(finalThinking ? { thinking: finalThinking } : {}),
            workLog: finalWorkLog,
            ...(changedFiles.length > 0 ? { changedFiles } : {}),
            ...(finalProposals.length > 0 ? { proposedChanges: finalProposals } : {}),
            ...(finalQuestion ? { question: finalQuestion } : {}),
            ...(finalDrawings.length > 0 ? { drawings: finalDrawings } : {}),
          });
          const statusUpdatesToSync: Array<{
            messageId: string;
            changeId: string;
            status: 'applied' | 'rejected';
          }> = [];
          set((state) => {
            // Preserve any Apply/Reject statuses clicked on ephemeral messages while recordTurn was in flight.
            const decidedByChangeId = new Map<string, 'applied' | 'rejected'>();
            const prevThread = state.agentThreads.find(
              (th) => th.id === targetThreadId || th.id === persisted.thread.id,
            );
            for (const msg of prevThread?.messages ?? []) {
              for (const ch of msg.proposedChanges ?? []) {
                if (ch.status === 'applied' || ch.status === 'rejected') {
                  decidedByChangeId.set(ch.id, ch.status);
                }
              }
            }
            const persistedThread: AgentThread = answered
              ? persisted.thread
              : { ...persisted.thread, state: finalState };
            const mergedThread: AgentThread =
              decidedByChangeId.size === 0
                ? persistedThread
                : {
                    ...persistedThread,
                    messages: persisted.thread.messages.map((msg) => {
                      if (!msg.proposedChanges || msg.proposedChanges.length === 0) return msg;
                      let changed = false;
                      const nextChanges = msg.proposedChanges.map((ch) => {
                        const decided = decidedByChangeId.get(ch.id);
                        if (decided && ch.status !== decided) {
                          changed = true;
                          statusUpdatesToSync.push({
                            messageId: msg.id,
                            changeId: ch.id,
                            status: decided,
                          });
                          return { ...ch, status: decided };
                        }
                        return ch;
                      });
                      return changed ? { ...msg, proposedChanges: nextChanges } : msg;
                    }),
                  };
            const hasTarget = state.agentThreads.some(
              (th) => th.id === mergedThread.id || th.id === targetThreadId,
            );
            const replaced = hasTarget
              ? state.agentThreads
                  .map((th) =>
                    th.id === mergedThread.id || th.id === targetThreadId ? mergedThread : th,
                  )
                  .filter(
                    (th, idx, arr) => arr.findIndex((item) => item.id === th.id) === idx,
                  )
              : [mergedThread, ...state.agentThreads];
            return {
              ...(state.activeThreadId === targetThreadId
                ? { activeThreadId: mergedThread.id }
                : {}),
              agentThreads: replaced,
            };
          });
          for (const upd of statusUpdatesToSync) {
            void client
              .call('agents.recordTurn', {
                threadId: persisted.thread.id,
                changeStatusUpdate: upd,
              })
              .catch(() => {});
          }
        } catch {
          if (get().lockStatus.locked) {
            // (The threads are read anew after the unlock: a turn kept here alone would be gone.)
            const before = existingThreads.filter((th) => th.id === targetThreadId);
            set((state) => ({
              agentThreads: state.agentThreads.flatMap((th) =>
                th.id === targetThreadId ? before : [th],
              ),
            }));
            throw new Error(translate(get().language, 'agentsLockedBeforeSaved'));
          }
          // Keep in-memory thread if vault isn't writable
        } finally {
          answeredThreadIds.delete(targetThreadId);
        }
        return;
      }
    }

    const sendPayload = {
      ...(params.threadId ? { threadId: params.threadId } : {}),
      ...(params.message !== undefined ? { message: params.message } : {}),
      ...(params.project ? { project: params.project } : {}),
      ...(params.model ? { model: params.model } : {}),
      ...(params.mode ? { mode: params.mode } : {}),
      ...(params.approvalDecision ? { approvalDecision: params.approvalDecision } : {}),
      ...(params.agentId ? { acpAgentId: params.agentId } : {}),
      ...(typeof params.notesAccess === 'boolean' ? { notesAccess: params.notesAccess } : {}),
      ...(params.envMode ? { envMode: params.envMode } : {}),
      ...(params.baseBranch ? { branch: params.baseBranch } : {}),
      ...(params.targetDeviceId ? { targetDeviceId: params.targetDeviceId } : {}),
    };
    const res = await client.call('agents.send', sendPayload);
    const ticket = agentsListOrder.begin();
    const list = await client.call('agents.list', {}).catch(() => null);
    if (list && ticket.take()) {
      set({
        ...openedThread(openedAtSend, res.thread.id),
        agentThreads: withAnsweredThreads(get().agentThreads, list.threads),
        agentDevices: list.devices,
        waitingAgentsCount: list.waitingCount,
        runningAgentsCount: list.runningCount,
      });
    } else {
      set((state) => ({
        ...openedThread(openedAtSend, res.thread.id),
        agentThreads: state.agentThreads.some((th) => th.id === res.thread.id)
          ? state.agentThreads.map((th) => (th.id === res.thread.id ? res.thread : th))
          : [res.thread, ...state.agentThreads],
      }));
    }
    params.onThread?.(res.thread.id, true);
  },

  setThreadNotesAccess: async (threadId, notesAccess) => {
    const trimmedId = threadId.trim();
    if (!trimmedId) return null;
    if (isTauriRuntime()) {
      const res = await acpThreadSetNotesAccess(trimmedId, notesAccess);
      if (res.ok) {
        set((state) => ({
          agentThreads: state.agentThreads.map((th) =>
            th.id === trimmedId
              ? {
                  ...th,
                  notesAccess: res.notesAccess,
                  ...(res.sessionId ? { acpSessionId: res.sessionId } : {}),
                }
              : th,
          ),
        }));
        const currentClient = get().client;
        if (currentClient) {
          const ticket = agentsListOrder.begin();
          void currentClient
            .call('agents.list', {})
            .then((refreshed) => {
              if (!refreshed.threads.some((th) => th.id === trimmedId) || !ticket.take()) return;
              set({
                agentThreads: refreshed.threads,
                agentDevices: refreshed.devices,
                waitingAgentsCount: refreshed.waitingCount,
                runningAgentsCount: refreshed.runningCount,
              });
            })
            .catch(() => {});
        }
      }
      return res;
    }

    const { client } = get();
    let updatedThread: AgentThread | null = null;
    if (client) {
      const recorded = await client
        .call('agents.recordTurn', { threadId: trimmedId, notesAccess })
        .catch(() => null);
      updatedThread = recorded?.thread ?? null;
    }
    set((state) => ({
      agentThreads: state.agentThreads.map((th) =>
        th.id === trimmedId
          ? updatedThread
            ? { ...updatedThread, notesAccess }
            : { ...th, notesAccess }
          : th,
      ),
    }));
    return {
      ok: true,
      threadId: trimmedId,
      notesAccess,
      restarted: false,
    };
  },

  delegateAgentThread: async (args) => {
    if (!isTauriRuntime()) return null;
    const openedAtSend = openConversation();
    const { vaultPath: notebook } = openedAtSend;
    const trimmedPrompt = args.prompt.trim();
    if (!args.parentThreadId.trim() || !trimmedPrompt) return null;

    const parentThread =
      get().agentThreads.find((th) => th.id === args.parentThreadId) ?? null;

    let targetSessionId: string | null = null;
    let onAcpEvent: ((ev: AcpEventDto) => void) | null = null;
    const earlyEvents: AcpEventDto[] = [];
    const unsubAcp = await subscribeAcpEvents((ev) => {
      if (!targetSessionId || !onAcpEvent) {
        earlyEvents.push(ev);
        return;
      }
      onAcpEvent(ev);
    });

    let acpRouted: AcpThreadSendResultDto;
    try {
      acpRouted = await acpThreadDelegate(args);
    } catch (err) {
      unsubAcp();
      throw err;
    }

    if (acpRouted.needsAcpSetup) {
      unsubAcp();
      const reason = defaultAcpSetupMessage(get().language, acpRouted.setupReason);
      set({ acpSetupNotice: reason });
      get().pushToast({
        id: `acp-setup-${Date.now()}`,
        message: reason,
        tone: 'warning',
      });
      throw new Error(reason);
    }

    if (acpRouted.routed && acpRouted.sessionId) {
      const delivery = acpRouted.deliveryId ? acpMessageDelivery(acpRouted.deliveryId) : null;
      if (delivery && acpRouted.threadId) {
        // (The dialog the task was written in is closed by then: it goes to the thread made for it.)
        giveBackToThread(get, notebook, acpRouted.threadId, trimmedPrompt, delivery);
      }
      await startAcpTurnStream({
        get,
        set,
        acpRouted: { ...acpRouted, sessionId: acpRouted.sessionId },
        trimmedMessage: trimmedPrompt,
        knownMessageIds: new Set(),
        notebook,
        openedAtSend,
        fallbackThreadId: acpRouted.threadId,
        effectiveProject: parentThread?.project,
        effectiveMode: parentThread?.mode ?? 'build',
        explicitAgentId: acpRouted.agentId ?? args.targetAgentId,
        explicitNotesAccess: acpRouted.notesAccess ?? args.notesAccess,
        explicitEnvMode:
          acpRouted.envMode ?? (args.envMode === 'worktree' ? 'worktree' : parentThread?.envMode),
        explicitTargetDeviceId: args.targetDeviceId ?? parentThread?.targetDeviceId,
        delivery,
        unsubAcp,
        earlyEvents,
        bindSubscription: (sid, handler) => {
          targetSessionId = sid;
          onAcpEvent = handler;
        },
      });
      return acpRouted;
    }

    unsubAcp();
    return acpRouted;
  },

  cancelActiveAiStream: async () => {
    const active = get().activeAiStream;
    if (!active) return;
    set({
      activeAiStream: {
        ...active,
        status: 'stopped',
      },
    });
    try {
      if (active.acpSessionId) {
        await acpSessionCancel(active.acpSessionId);
      } else {
        await aiCancelStream(active.streamId);
      }
    } catch {
      // ignore cancellation race
    }
  },

  forkAgentThread: async (threadId, fromMessageId, title) => {
    const { client, language } = get();
    if (!client) return null;
    try {
      const res = await client.call('agents.fork', {
        threadId,
        ...(fromMessageId ? { fromMessageId } : {}),
        ...(title ? { title } : {}),
      });
      const ticket = agentsListOrder.begin();
      const list = await client.call('agents.list', {});
      set({
        activeThreadId: res.thread.id,
        ...(ticket.take()
          ? {
              agentThreads: withAnsweredThreads(get().agentThreads, list.threads),
              agentDevices: list.devices,
              waitingAgentsCount: list.waitingCount,
              runningAgentsCount: list.runningCount,
            }
          : {}),
      });
      get().pushToast({
        id: `ai-fork-${Date.now()}`,
        message: translate(language, 'aiChatForked'),
        tone: 'success',
      });
      return res.thread;
    } catch {
      return null;
    }
  },

  renameAgentThread: async (threadId, title) => {
    const { client, vaultPath } = get();
    if (!client || !title.trim()) return null;
    try {
      const res = await client.call('agents.rename', { threadId, title: title.trim() });
      renameThreadPrompts(vaultPath, res.thread.id, res.thread.title);
      set((state) => ({
        agentThreads: state.agentThreads.map((th) =>
          th.id === res.thread.id ? res.thread : th,
        ),
      }));
      return res.thread;
    } catch {
      return null;
    }
  },

  deleteAgentThread: async (threadId) => {
    const { client, vaultPath } = get();
    if (!client) return false;
    deletedHere.add(threadId);
    try {
      const res = await client.call('agents.delete', { threadId });
      if (res.deleted) {
        // What was being written to it goes with it.
        forgetThreadPrompts(vaultPath, threadId);
        const ticket = agentsListOrder.begin();
        const list = await client.call('agents.list', {});
        const isNewest = ticket.take();
        set((state) => ({
          // (A newer list may have come first, with the thread that the built-in AI still answers.)
          agentThreads: state.agentThreads.filter((th) => th.id !== threadId),
          ...(isNewest
            ? {
                agentThreads: withAnsweredThreads(
                  state.agentThreads.filter((th) => th.id !== threadId),
                  list.threads,
                ),
                agentDevices: list.devices,
                waitingAgentsCount: list.waitingCount,
                runningAgentsCount: list.runningCount,
              }
            : {}),
          activeThreadId:
            state.activeThreadId === threadId ? (list.threads[0]?.id ?? null) : state.activeThreadId,
        }));
      }
      return res.deleted;
    } catch {
      return false;
    } finally {
      deletedHere.delete(threadId);
    }
  },

  recordAgentTurn: async (params) => {
    const { client } = get();
    if (!client) return null;
    try {
      const res = await client.call('agents.recordTurn', params);
      set((state) => ({
        activeThreadId: res.thread.id,
        agentThreads: state.agentThreads.some((th) => th.id === res.thread.id)
          ? state.agentThreads.map((th) => (th.id === res.thread.id ? res.thread : th))
          : [res.thread, ...state.agentThreads],
      }));
      return res.thread;
    } catch {
      return null;
    }
  },

  applyAiProposedChange: async (threadId, messageId, change, options) => {
    const { client } = get();
    const isCreate = change.action === 'create';
    // An edit is made from the note as it was when proposed: write it only over that text.
    const baseContent = isCreate ? undefined : (options?.baseContent ?? change.before);
    const markConflict = (currentContent: string) =>
      set((state) => ({
        aiChangeConflicts: { ...state.aiChangeConflicts, [change.id]: currentContent },
      }));
    try {
      if (isTauriRuntime()) {
        const res = await aiApplyProposedChange({
          pageId: change.pageId,
          title: change.title,
          action: change.action,
          content: change.after,
          ...(baseContent !== undefined ? { baseContent } : {}),
        });
        if (res.conflict) {
          markConflict(res.currentContent ?? '');
          return false;
        }
        if (!res.ok) return false;
      } else if (client) {
        if (isCreate) {
          const created = await client.call('page.create', { title: change.title || change.pageId });
          // The answer is a note already there when only the letter case differs: it is not this
          // proposal's to write, as on the desktop (`apply_proposed_change_on_backend`).
          if (created.existing) {
            markConflict(created.content);
            return false;
          }
          await client.call('page.write', {
            pageId: created.id,
            content: change.after,
            baseContent: created.content,
          });
        } else {
          try {
            await client.call('page.write', {
              pageId: change.pageId,
              content: change.after,
              ...(baseContent !== undefined ? { baseContent } : {}),
            });
          } catch (err) {
            const conflict = rpcConflictOf(err);
            if (conflict) {
              markConflict(conflict.currentContent);
              return false;
            }
            throw err;
          }
        }
      }
      set((state) => ({ aiChangeConflicts: omitKey(state.aiChangeConflicts, change.id) }));
      set((state) => ({
        activeAiStream:
          state.activeAiStream && state.activeAiStream.messageId === messageId
            ? {
                ...state.activeAiStream,
                proposedChanges: state.activeAiStream.proposedChanges.map((c) =>
                  c.id === change.id ? { ...c, status: 'applied' } : c,
                ),
              }
            : state.activeAiStream,
        agentThreads: state.agentThreads.map((th) =>
          th.id !== threadId
            ? th
            : {
                ...th,
                messages: th.messages.map((m) =>
                  m.id !== messageId || !m.proposedChanges
                    ? m
                    : {
                        ...m,
                        proposedChanges: m.proposedChanges.map((c) =>
                          c.id === change.id ? { ...c, status: 'applied' } : c,
                        ),
                      },
                ),
              },
        ),
      }));
      if (client) {
        await client
          .call('agents.recordTurn', {
            threadId,
            changeStatusUpdate: { messageId, changeId: change.id, status: 'applied' },
          })
          .catch(() => {});
        await get().refreshCoreData();
      }
      return true;
    } catch {
      return false;
    }
  },

  refreshAiChangeConflict: async (change) => {
    const { client } = get();
    if (!client || !(change.id in get().aiChangeConflicts)) return;
    try {
      const page = await client.call('page.read', { pageId: change.pageId });
      set((state) =>
        change.id in state.aiChangeConflicts
          ? { aiChangeConflicts: { ...state.aiChangeConflicts, [change.id]: page.content } }
          : {},
      );
    } catch {
      // The note is gone or unreadable: keep the text last seen.
    }
  },

  rejectAiProposedChange: async (threadId, messageId, changeId) => {
    const { client } = get();
    set((state) => ({ aiChangeConflicts: omitKey(state.aiChangeConflicts, changeId) }));
    set((state) => ({
      activeAiStream:
        state.activeAiStream && state.activeAiStream.messageId === messageId
          ? {
              ...state.activeAiStream,
              proposedChanges: state.activeAiStream.proposedChanges.map((c) =>
                c.id === changeId ? { ...c, status: 'rejected' } : c,
              ),
            }
          : state.activeAiStream,
      agentThreads: state.agentThreads.map((th) =>
        th.id !== threadId
          ? th
          : {
              ...th,
              messages: th.messages.map((m) =>
                m.id !== messageId || !m.proposedChanges
                  ? m
                  : {
                      ...m,
                      proposedChanges: m.proposedChanges.map((c) =>
                        c.id === changeId ? { ...c, status: 'rejected' } : c,
                      ),
                    },
              ),
            },
      ),
    }));
    if (client) {
      await client
        .call('agents.recordTurn', {
          threadId,
          changeStatusUpdate: { messageId, changeId, status: 'rejected' },
        })
        .catch(() => {});
    }
  },

  answerAiQuestion: async (threadId, messageId, answer) => {
    const { client, vaultPath: notebook, agentThreads } = get();
    const name = agentThreads.find((th) => th.id === threadId)?.title ?? '';
    set((state) => ({
      agentThreads: state.agentThreads.map((th) =>
        th.id !== threadId
          ? th
          : {
              ...th,
              messages: th.messages.map((m) =>
                m.id !== messageId || !m.question
                  ? m
                  : {
                      ...m,
                      question: {
                        ...m.question,
                        ...(answer.optionId ? { selectedOptionId: answer.optionId } : {}),
                        ...(answer.customAnswer ? { customAnswer: answer.customAnswer } : {}),
                      },
                    },
              ),
            },
      ),
    }));
    if (client) {
      await client
        .call('agents.recordTurn', {
          threadId,
          questionAnswerUpdate: {
            messageId,
            ...(answer.optionId ? { optionId: answer.optionId } : {}),
            ...(answer.customAnswer ? { customAnswer: answer.customAnswer } : {}),
          },
        })
        .catch(() => {});
    }
    try {
      await get().sendAgentMessage({
        threadId,
        message: answer.displayLabel,
        openedAtSend: null,
      });
    } catch (err) {
      // (The question takes one answer: what did not go waits in the composer of its thread, and
      // nowhere once that is deleted.)
      if (!(await isThreadGone(notebook, threadId))) {
        updatePromptDraft({ of: 'thread', vaultPath: notebook, threadId }, (now) => ({
          text: [now.text, answer.displayLabel].filter((text) => text.trim()).join('\n\n'),
          name: now.name || name,
        }));
      }
      get().pushToast({
        id: `agents-not-sent-${threadId}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    }
  },

  setChatSidePaneOpen: (open) =>
    set((s) => ({
      chatSidePaneOpen: open,
      inspectorOpen: open ? false : s.inspectorOpen,
    })),

  setChatPaneThreadId: (threadId) => set({ chatPaneThreadId: threadId }),

  toggleChatSidePane: () =>
    set((s) => {
      const next = !s.chatSidePaneOpen;
      return {
        chatSidePaneOpen: next,
        inspectorOpen: next ? false : s.inspectorOpen,
      };
    }),

  openAiReportDialog: (target) => set({ aiReportTarget: target }),
  closeAiReportDialog: () => set({ aiReportTarget: null }),

  playGlobalMedia: (track) => set({ mediaPlayer: track }),
  setMediaFullscreenOpen: (open) =>
    set((s) => ({
      mediaPlayer: s.mediaPlayer ? { ...s.mediaPlayer, fullscreenOpen: open } : null,
    })),
  updateGlobalMediaTranscript: (path, segments) =>
    set((s) => ({
      mediaPlayer:
        s.mediaPlayer && s.mediaPlayer.path === path
          ? { ...s.mediaPlayer, transcript: segments }
          : s.mediaPlayer,
    })),
  closeGlobalMedia: () => set({ mediaPlayer: null }),

  startDictation: (target = 'editor') => set({ dictationOpen: true, dictationTarget: target }),
  stopDictation: () => set({ dictationOpen: false }),

  loadUserMacros: async () => {
    const { client } = get();
    if (!client) return get().userMacros;
    // The engine names the built-in macros in the language it has when it is asked, so an answer
    // sent before a language change must not put the old names back (nor one for another notebook).
    const ticket = macrosGuard.begin();
    try {
      const res = await client.call('macros.list', {});
      if (!ticket.isCurrent()) return get().userMacros;
      if (get().lockStatus.locked) {
        refusedByLock.add('loadUserMacros');
        return get().userMacros;
      }
      set({ userMacros: res.macros, macrosFileProblem: res.fileProblem ?? null });
      return res.macros;
    } catch (err) {
      if (normalizeRpcError(err).code === 'locked') refusedByLock.add('loadUserMacros');
      return get().userMacros;
    }
  },

  saveUserMacro: async (params) => {
    const { client } = get();
    if (!client) return null;
    const ticket = macrosGuard.begin();
    const res = await client.call('macros.save', params);
    if (ticket.isCurrent()) set({ userMacros: res.macros, macrosFileProblem: null });
    // A list asked for meanwhile may have been read before the save, or may have failed.
    else void get().loadUserMacros();
    return res.macro;
  },

  deleteUserMacro: async (id) => {
    const { client } = get();
    if (!client) return false;
    const ticket = macrosGuard.begin();
    const res = await client.call('macros.delete', { id });
    if (ticket.isCurrent()) set({ userMacros: res.macros, macrosFileProblem: null });
    else void get().loadUserMacros();
    return res.deleted;
  },

  expandMacro: async (source, opts) => {
    const extMatch = /^\{\{\s*ext:([^/\s}]+)(?:\/([^\s}]+))?(?:\s+([\s\S]*?))?\s*\}\}$/i.exec(
      source.trim(),
    );
    if (extMatch && isTauriRuntime()) {
      const extId = extMatch[1]!;
      const macroName = extMatch[2] || 'default';
      const args = extMatch[3]?.trim() ?? '';
      try {
        const vmRes = await extVmEvalMacro(extId, macroName, args, opts?.pagePath);
        if (vmRes.ok || vmRes.state !== 'unknown') {
          return {
            ok: vmRes.ok,
            expanded: vmRes.ok ? vmRes.text : source,
            state: vmRes.state,
            builtIn: false,
            ...(vmRes.error ? { error: vmRes.error } : {}),
          };
        }
      } catch {
        // Fall through to RPC macros.expand when native VM evaluation fails.
      }
    }
    const { client } = get();
    if (!client) {
      return { ok: false, expanded: source, state: 'unknown', builtIn: false };
    }
    return client.call('macros.expand', {
      source,
      ...(opts?.pagePath ? { pagePath: opts.pagePath } : {}),
      ...(opts?.pageTitle ? { pageTitle: opts.pageTitle } : {}),
      ...(opts?.selection ? { selection: opts.selection } : {}),
    });
  },

  openMacroManager: (opts) => {
    void get().loadUserMacros();
    set({
      macroDialog: {
        mode: 'manage',
        ...(opts?.initialQuery ? { initialQuery: opts.initialQuery } : {}),
        ...(opts?.initialMacroId ? { initialMacroId: opts.initialMacroId } : {}),
      },
    });
  },

  openExtMacroDialog: (opts) => set({ macroDialog: { mode: 'extension', ...opts } }),
  closeMacroDialog: () => set({ macroDialog: null }),

  openExtensionApproval: (extensionId, path) =>
    set({ extensionApprovalTarget: { extensionId, ...(path ? { path } : {}) } }),
  closeExtensionApproval: () => set({ extensionApprovalTarget: null }),

  openExtensionQuestion: (q, nativeCtx) =>
    set({ extensionQuestion: q, extensionQuestionNative: nativeCtx ?? null }),
  answerExtensionQuestion: async (payload) => {
    const { client, extensionQuestion, extensionQuestionNative, pushToast } = get();
    if (!extensionQuestion) {
      set({ extensionQuestion: null, extensionQuestionNative: null });
      return;
    }
    if (extensionQuestionNative?.nativeVm) {
      if (answeringQuestions.has(extensionQuestion)) return;
      answeringQuestions.add(extensionQuestion);
      const answer = payload.cancelled
        ? undefined
        : payload.choice !== undefined
          ? payload.choice
          : payload.text !== undefined
            ? payload.text
            : payload.formValues;
      const closeIfShown = () => {
        if (get().extensionQuestion === extensionQuestion) {
          set({ extensionQuestion: null, extensionQuestionNative: null });
        }
      };
      let res: ExtCommandResultDto;
      try {
        res = await whileExtensionWorks(
          get,
          extensionQuestion.extensionTitle || extensionQuestion.extensionId,
          () =>
            extVmAnswerQuestion({
              callId: extensionQuestion.serial,
              isWasm: extensionQuestionNative.isWasm,
              cancelled: Boolean(payload.cancelled),
              ...(answer !== undefined ? { answer } : {}),
            }),
          // The command went on to something long: its question is answered and goes.
          closeIfShown,
        );
      } finally {
        answeringQuestions.delete(extensionQuestion);
      }
      if (res.question) {
        set({
          extensionQuestion: res.question,
          extensionQuestionNative: {
            ...extensionQuestionNative,
            isWasm: res.question.isWasm ?? extensionQuestionNative.isWasm,
          },
        });
        return;
      }
      closeIfShown();
      if (!payload.cancelled) {
        if (res.toast) {
          const { openPage } = res;
          pushToast({
            id: `ext-q-${Date.now()}`,
            message: res.toast,
            tone: res.toastTone
              ? extensionToastTone(res.toastTone, res.ok)
              : res.ok
                ? 'success'
                : 'warning',
            ...(openPage
              ? { actionLabel: openPage, onAction: () => openExtensionPage(get, openPage) }
              : {}),
          });
        } else if (res.error) {
          pushToast({
            id: `ext-q-err-${Date.now()}`,
            message: res.error,
            tone: 'danger',
          });
        }
      }
      extensionQuestionNative.onResolved?.(res);
      return;
    }
    if (!client) {
      set({ extensionQuestion: null, extensionQuestionNative: null });
      return;
    }
    if (answeringQuestions.has(extensionQuestion)) return;
    answeringQuestions.add(extensionQuestion);
    let next: ExtensionQuestionDto | null = null;
    try {
      const res = await client.call('extensions.answerQuestion', {
        serial: extensionQuestion.serial,
        ...payload,
      });
      next = res.nextQuestion ?? null;
      if (!payload.cancelled && res.message) {
        pushToast({
          id: `ext-q-${Date.now()}`,
          message: res.message,
          tone: res.ok ? 'success' : 'warning',
        });
      }
    } catch (err) {
      // Nothing was written, and the shell waits for no answer to this question any more.
      const message = err instanceof Error ? err.message : String(err);
      if (payload.cancelled) {
        void diagLogEvent('app', 'warning', `an extension's question: ${message}`);
      } else {
        pushToast({ id: `ext-q-err-${Date.now()}`, message, tone: 'danger' });
      }
    } finally {
      answeringQuestions.delete(extensionQuestion);
    }
    if (get().extensionQuestion === extensionQuestion) {
      set({ extensionQuestion: next, extensionQuestionNative: null });
    }
  },
  closeExtensionQuestion: () => {
    void get().answerExtensionQuestion({ cancelled: true });
  },

  openExtensionSettings: (extensionId, extensionName) =>
    set({
      extensionSettingsTarget: {
        extensionId,
        ...(extensionName ? { extensionName } : {}),
      },
    }),
  closeExtensionSettings: () => set({ extensionSettingsTarget: null }),

  loadExtensionContributions: async () => {
    const { client } = get();
    if (!client) return get().extensionContributions;
    const ticket = contributionsGuard.begin();
    try {
      const res = await client.call('extensions.contributions', {});
      if (!ticket.isCurrent()) return get().extensionContributions;
      if (get().lockStatus.locked) {
        refusedByLock.add('loadExtensionContributions');
        return get().extensionContributions;
      }
      set({ extensionContributions: res.items });
      return res.items;
    } catch (err) {
      if (normalizeRpcError(err).code === 'locked') refusedByLock.add('loadExtensionContributions');
      return get().extensionContributions;
    }
  },

  activateExtensionContribution: async (item, ctx) => {
    const { client, pushToast, navigate } = get();
    if (!client) return null;
    try {
      // A command of the palette, the app's or another extension's: the window runs it.
      if (item.actionKind === 'run' && item.target) {
        await get().runCommand(item.target);
        return null;
      }
      // The app's VM runs the commands of every extension, the built-in ones too. It is told
      // the page the item was used on (`ctx.page`); the rest of the item's context reaches the
      // commands the shell runs (docs/EXTENSIONS.md "Items of the UI").
      if (item.actionKind === 'command' && isTauriRuntime()) {
        const page = contributionPageName(item.slot, ctx);
        await get().runExtensionCommand(
          item.extension,
          item.target ?? item.id,
          page !== undefined ? { page } : undefined,
        );
        return null;
      }
      // An item with no page of its own runs on the page on screen (`ctx.page`); a place that
      // shows no page says so with ''.
      const { activeDestination, activePage } = get();
      const pagePath =
        ctx?.pagePath !== undefined
          ? ctx.pagePath
          : activeDestination === 'page'
            ? activePage?.id
            : undefined;
      const res = await client.call('extensions.activateContribution', {
        extension: item.extension,
        id: item.id,
        slot: item.slot,
        ...(pagePath ? { pagePath } : {}),
        ...(ctx?.line !== undefined ? { line: ctx.line } : {}),
        ...(ctx?.selection ? { selection: ctx.selection } : {}),
        ...(ctx?.path !== undefined ? { path: ctx.path, folder: ctx.folder === true } : {}),
        ...(ctx?.shared ? { shared: ctx.shared } : {}),
      });
      if (res.question) {
        set({ extensionQuestion: res.question, extensionQuestionNative: null });
      }
      if (res.openPageId) {
        await get().openPage(res.openPageId);
      } else if (res.openDestination) {
        if (res.openDestination.startsWith('extension:')) {
          const rest = res.openDestination.slice('extension:'.length);
          const lastColon = rest.lastIndexOf(':');
          const extensionId = lastColon > 0 ? rest.slice(0, lastColon) : rest;
          const viewId = lastColon > 0 ? rest.slice(lastColon + 1) : 'main';
          await navigate({ destination: 'extension', extensionId, viewId });
        } else {
          await navigate({ destination: res.openDestination as never });
        }
      }
      if (res.message && !res.question) {
        pushToast({
          id: `ext-contrib-${Date.now()}`,
          message: res.message,
          tone: res.ok ? 'success' : 'warning',
        });
      }
      return res.insertText ?? null;
    } catch (err) {
      pushToast({
        id: `ext-contrib-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
      return null;
    }
  },

  loadExtensions: async () => {
    const { client } = get();
    if (!client) return;
    const ticket = extensionsGuard.begin();
    const res = await client.call('extensions.list', {});
    if (!ticket.isCurrent()) return;
    set({ extensions: res.extensions, extensionOverlay: res.overlay ?? null });
  },

  refreshExtensionList: async () => {
    try {
      await get().loadExtensions();
    } catch (err) {
      // The list there is stays: running what it offers is checked again by the VM and the shell.
      void diagLogEvent(
        'app',
        'warning',
        `extensions could not be listed: ${err instanceof Error ? err.message : String(err)}`,
      );
    }
  },

  followLuauExtensions: (options) => {
    const { vaultPath, language, restrictedMode, activeDestination, extensions } = get();
    // Restricted mode offers nothing of the notebook's, so there is nothing to know.
    if (!isTauriRuntime() || !vaultPath || restrictedMode) return;
    const wanted = luauExtensionsKey(extensions);
    const key = `${vaultPath}\n${language}\n${wanted}`;
    // A notebook without Luau of its own never starts the VM, which would read all its notes.
    if (!wanted && !luauFollowed.ran) return;
    if (!options?.changed && key === luauFollowed.key) return;
    luauFollowed = { key, ran: wanted !== '' };
    // What it registers comes back in `extensions.list` after an `extensions.changed`, which the
    // VM's answer brings when it is news. (The Extensions page asks the VM itself.)
    if (activeDestination !== 'extensions') void extVmList(language);
  },

  bypassViewReplacement: (builtin) => {
    set((state) => ({
      bypassedViewReplacements: {
        ...state.bypassedViewReplacements,
        [builtin]: true,
      },
    }));
  },

  toggleExtension: async (id, enabled) => {
    const { client } = get();
    if (!client) return;
    const res = await client.call('extensions.toggle', { id, enabled });
    const toggledCanonical = canonicalExtensionId(res.extension.id);
    set((state) => {
      const nextExtensions = state.extensions.map((ext) =>
        ext.id === id || canonicalExtensionId(ext.id) === toggledCanonical ? res.extension : ext,
      );
      const shouldCloseQuestion =
        !res.extension.enabled &&
        state.extensionQuestion !== null &&
        canonicalExtensionId(state.extensionQuestion.extensionId) === toggledCanonical;
      return {
        extensions: nextExtensions,
        ...(shouldCloseQuestion
          ? { extensionQuestion: null, extensionQuestionNative: null }
          : {}),
      };
    });
    const ticket = extensionsGuard.begin();
    const [extList, cmdsRes, layoutRes] = await Promise.all([
      client.call('extensions.list', {}).catch(() => null),
      client.call('commands.list', {}).catch(() => null),
      client.call('layout.get', {}).catch(() => null),
      get().loadExtensionContributions(),
    ]);
    set((state) => ({
      ...(extList && ticket.isCurrent()
        ? {
            extensions: extList.extensions,
            extensionOverlay: extList.overlay ?? null,
          }
        : {}),
      ...(cmdsRes
        ? {
            commands: cmdsRes.commands,
            recentCommandIds: cmdsRes.recentIds,
          }
        : {}),
      ...(layoutRes ? { uiLayout: layoutRes } : {}),
      bypassedViewReplacements: enabled ? {} : state.bypassedViewReplacements,
    }));
    if (!res.extension.enabled) {
      await reconcileDisabledExtensionState(client, get, set);
    }
  },

  runExtensionCommand: async (extensionId, commandId, options) => {
    const { client, activeDestination, activePage, extensions, extensionOverlay } = get();
    // `ctx.page`: the page it is run on, else the page on screen, none in a view that is no page.
    const page =
      options && 'page' in options
        ? options.page || undefined
        : activeDestination === 'page'
          ? activePage?.title
          : undefined;
    const name =
      extensions.find((ext) => ext.id === extensionId)?.name ??
      extensionOverlay?.commands?.find((cmd) => cmd.extension === extensionId)?.extensionTitle ??
      extensionId;
    const say = (message: string, tone: ToastItem['tone'], openPage?: string) =>
      get().pushToast({
        id: `ext-${extensionId}-${commandId}-${Date.now()}`,
        message,
        tone,
        ...(openPage
          ? { actionLabel: openPage, onAction: () => openExtensionPage(get, openPage) }
          : {}),
      });

    if (isTauriRuntime()) {
      await ipcReportUiState(buildLiveUiStatePayload(get()));
      // The app's VM runs every extension; what it answers is the answer, an error too.
      const res = await whileExtensionWorks(get, name, () =>
        extVmRunCommand({ extensionId, commandId, ...(page ? { page } : {}) }),
      );
      if (res.mutatedPaths.length > 0) await get().refreshCoreData();
      if (res.question) {
        get().openExtensionQuestion(res.question, {
          nativeVm: true,
          isWasm: Boolean(res.question.isWasm),
          onResolved: (resolved) => {
            if (resolved.mutatedPaths.length > 0) void get().refreshCoreData();
          },
        });
      } else if (!res.ok) {
        say(res.error ?? translate(get().language, 'extCommandFailed', { name }), 'danger');
      } else if (res.toast) {
        say(res.toast, extensionToastTone(res.toastTone, true), res.openPage);
      }
      return;
    }

    if (!client) return;
    const res = await client.call('extensions.runCommand', {
      extensionId,
      commandId,
      ...(page ? { page } : {}),
    });
    if (res.question) {
      get().openExtensionQuestion(res.question);
    } else if (res.message) {
      say(res.message, res.ok ? 'success' : 'warning');
    }
  },

  loadProjects: async () => {
    const { client } = get();
    if (!client) return;
    const res = await client.call('projects.list', {});
    set({ projects: res.projects });
  },

  loadBackups: async () => {
    const { client } = get();
    if (!client) return;
    const res = await client.call('backups.list', {});
    set({ backupsInfo: res });
  },

  createBackup: async () => {
    const { client } = get();
    if (!client) return;
    const res = await client.call('backups.create', {});
    const list = await client.call('backups.list', {});
    set({ backupsInfo: list });
    if (res.message) {
      get().pushToast({
        id: `backup-${Date.now()}`,
        message: res.message,
        tone: res.created ? 'success' : 'warning',
      });
    }
  },

  saveBackupsConfig: async (patch) => {
    const { client } = get();
    if (!client) return null;
    const list = await client.call('backups.saveConfig', patch);
    set({ backupsInfo: list });
    return list;
  },

  deleteBackup: async (backupName) => {
    const { client, language } = get();
    if (!client) return null;
    const res = await client.call('backups.delete', { backupName });
    set({ backupsInfo: res.list });
    if (res.deleted) {
      get().pushToast({
        id: `backup-del-${Date.now()}`,
        message: translate(language, 'lifecycleBackupsDeletedToast', { name: backupName }),
        tone: 'neutral',
      });
    }
    return res;
  },

  restoreBackupFromFile: async (params) => {
    const { client } = get();
    if (!client) return null;
    const res = await client.call('backups.restoreFromFile', params);
    if (res.ok && !res.dryRun) {
      await Promise.all([get().refreshCoreData(), get().loadBackups()]);
    }
    return res;
  },

  runScheduledBackup: async () => {
    const { client } = get();
    if (!client) return null;
    const res = await client.call('backups.runScheduled', {});
    if (res.created) {
      await get().loadBackups();
    }
    return res;
  },

  loadIoFormats: async () => {
    const { client } = get();
    if (!client) return;
    const res = await client.call('io.formats', {});
    set({ ioFormats: res });
  },

  loadIoCapabilities: async () => {
    const caps = await ioListCapabilities();
    set({
      ioCapabilities:
        caps.importers.length > 0 || caps.exporters.length > 0 ? caps : null,
    });
  },

  previewExportPlan: async (params) => {
    const { client } = get();
    if (!client) return;
    const res = await client.call('io.exportPlan', params);
    set({ ioExportPlan: res });
  },

  loadFlashcards: async () => {
    const { client, extensions } = get();
    if (!client || !isExtensionEnabled(extensions, 'fiszki')) return;
    try {
      const res = await client.call('flashcards.due', {});
      set({
        flashcards: res.cards,
        flashcardsDecks: res.decks ?? [],
        flashcardsDueCount: res.dueCount,
        flashcardsReviewedToday: res.reviewedToday,
      });
    } catch {
      // Extension may have been disabled mid-flight.
    }
  },

  reviewFlashcard: async (cardId, rating) => {
    const { client } = get();
    if (!client) return;
    const reviewRes = await client.call('flashcards.review', { cardId, rating });
    const [refreshed, stats] = await Promise.all([
      client.call('flashcards.due', {}),
      client.call('flashcards.stats', {}),
    ]);
    const undoSteps = reviewRes.undoSteps;
    set((state) => ({
      flashcards: refreshed.cards,
      flashcardsDecks: refreshed.decks ?? [],
      flashcardsDueCount: refreshed.dueCount,
      flashcardsReviewedToday: refreshed.reviewedToday,
      flashcardsStats: stats,
      ...(undoSteps && undoSteps.length > 0
        ? { flashcardsUndoSteps: [...state.flashcardsUndoSteps.slice(-19), undoSteps] }
        : {}),
    }));
  },

  undoLastFlashcardReview: async () => {
    const { client, flashcardsUndoSteps } = get();
    if (!client || flashcardsUndoSteps.length === 0) return false;
    const steps = flashcardsUndoSteps[flashcardsUndoSteps.length - 1]!;
    const undoRes = await client.call('flashcards.undo', { steps });
    const [refreshed, stats] = await Promise.all([
      client.call('flashcards.due', {}),
      client.call('flashcards.stats', {}),
    ]);
    set((state) => ({
      flashcards: refreshed.cards,
      flashcardsDecks: refreshed.decks ?? [],
      flashcardsDueCount: refreshed.dueCount,
      flashcardsReviewedToday: refreshed.reviewedToday,
      flashcardsStats: stats,
      flashcardsUndoSteps: state.flashcardsUndoSteps.filter((entry) => entry !== steps),
    }));
    return undoRes.undone;
  },

  loadFlashcardsStats: async () => {
    const { client, extensions } = get();
    if (!client || !isExtensionEnabled(extensions, 'fiszki')) return;
    try {
      const stats = await client.call('flashcards.stats', {});
      set({ flashcardsStats: stats });
    } catch {
      // Extension disabled.
    }
  },

  loadFlashcardsSettings: async () => {
    const { client, extensions } = get();
    if (!client || !isExtensionEnabled(extensions, 'fiszki')) return;
    try {
      const cfg = await client.call('flashcards.getSettings', {});
      set({ flashcardsSettings: cfg });
    } catch {
      // Extension disabled.
    }
  },

  saveFlashcardsSettings: async (patch) => {
    const { client } = get();
    if (!client) return null;
    const cfg = await client.call('flashcards.saveSettings', patch);
    set({ flashcardsSettings: cfg });
    await Promise.all([get().loadFlashcards(), get().loadFlashcardsStats()]);
    return cfg;
  },

  fitFlashcardsFsrs: async (params = {}) => {
    const { client } = get();
    if (!client) return null;
    const res = await client.call('flashcards.fitFsrs', params);
    await Promise.all([
      get().loadFlashcards(),
      get().loadFlashcardsStats(),
      get().loadFlashcardsSettings(),
    ]);
    return res;
  },

  loadHabits: async () => {
    const { client, extensions, vaultPath: expectedVaultPath } = get();
    if (!client || !isExtensionEnabled(extensions, 'nawyki')) return;
    try {
      let res: RpcResult<'habits.summary'>;
      let ticks: number;
      do {
        ticks = habitTicks;
        res = await client.call('habits.summary', {});
        if (get().vaultPath !== expectedVaultPath) return;
        // A day ticked meanwhile may not be in it yet.
      } while (ticks !== habitTicks);
      set(habitsPatch(res));
    } catch {
      // Extension disabled.
    }
  },

  toggleHabit: async (habitId, date) => {
    const { client } = get();
    if (!client) return;
    const res = await client.call('habits.toggle', { habitId, date });
    habitTicks += 1;
    set((state) => ({
      habits: state.habits.map((h) => (h.id === habitId ? res.habit : h)),
    }));
  },

  createHabit: async (params) => {
    const { client } = get();
    if (!client) return null;
    const res = await client.call('habits.create', params);
    set((state) => ({ habits: [...state.habits, res.habit] }));
    // Beside the new one another habit may be shown with its tags from now on.
    await get().loadHabits();
    return res.habit;
  },

  updateHabit: async (params) => {
    const { client } = get();
    if (!client) return null;
    const res = await client.call('habits.update', params);
    set((state) => ({
      habits: state.habits.map((h) => (h.id === params.habitId ? res.habit : h)),
    }));
    // A new name can change how another habit is shown.
    await get().loadHabits();
    return res.habit;
  },

  deleteHabit: async (habitId) => {
    const { client } = get();
    if (!client) return false;
    const res = await client.call('habits.delete', { habitId });
    if (res.deleted) {
      set((state) => ({ habits: state.habits.filter((h) => h.id !== habitId) }));
      // One of the same name but for a link may be shown without it from now on.
      await get().loadHabits();
    }
    return res.deleted;
  },

  logHabit: async (params) => {
    const { client } = get();
    if (!client) return null;
    const res = await client.call('habits.log', params);
    habitTicks += 1;
    set((state) => ({
      habits: state.habits.map((h) => (h.id === params.habitId ? res.habit : h)),
    }));
    return res.habit;
  },

  loadGymSummary: async (weeks) => {
    const { client, extensions } = get();
    if (!client || !isExtensionEnabled(extensions, 'silownia')) return;
    try {
      const res = await client.call('gym.summary', weeks !== undefined ? { weeks } : {});
      set({ gymSummary: res, gymUnit: res.unit });
    } catch {
      // Extension disabled.
    }
  },

  setGymUnit: async (unit) => {
    const { client } = get();
    if (!client) return;
    await client.call('extensions.setSetting', {
      extensionId: 'silownia',
      key: 'unit',
      value: unit,
    });
    await get().loadGymSummary(8);
  },

  setGymRest: async (seconds) => {
    const { client } = get();
    if (!client) return;
    await client.call('extensions.setSetting', {
      extensionId: 'silownia',
      key: 'rest',
      value: seconds,
    });
    await get().loadGymSummary(8);
  },

  logGymSet: async (params) => {
    const { client } = get();
    if (!client) return null;
    const res = await client.call('gym.logSet', params);
    set({ gymSummary: res.summary, gymUnit: res.summary.unit });
    return res;
  },

  startGymPlan: async (params) => {
    const { client } = get();
    if (!client) return null;
    const res = await client.call('gym.startPlan', params);
    set({ gymSummary: res.summary, gymUnit: res.summary.unit });
    return res;
  },

  toggleGymExercise: async (params) => {
    const { client } = get();
    if (!client) return null;
    const res = await client.call('gym.toggleExercise', params);
    set({ gymSummary: res.summary, gymUnit: res.summary.unit });
    return res;
  },

  logGymWeight: async (params) => {
    const { client } = get();
    if (!client) return null;
    const res = await client.call('gym.logWeight', params);
    set({ gymSummary: res.summary, gymUnit: res.summary.unit });
    return res;
  },

  loadCanvas: async (canvasId = 'canvas-main') => {
    const { client, vaultPath } = get();
    if (!client) return;
    const ticket = canvasLoadGuard.begin();
    const follows = canvasFollowGuard.watch();
    // An explicit board is on its way: `CanvasView`'s first-listed-board fallback waits for it.
    // A read of the synthetic `canvas-main` asks for no board in particular and lets it run.
    set({ canvasRequestedId: canvasId === 'canvas-main' ? null : canvasId });
    let isOver = () => {};
    canvasReading = new Promise((resolve) => {
      isOver = resolve;
    });
    try {
      const doc = await readCanvas(client, canvasId);
      if (ticket.isCurrent()) {
        set({ activeCanvas: doc, canvasRequestedId: null });
        // A change was told meanwhile that this answer may not know of.
        if (!follows.isCurrent()) void get().followCanvas();
      }
    } catch (err) {
      const draft = getCanvasDraft(canvasDraftKey(vaultPath, canvasId));
      if (ticket.isCurrent()) set({ canvasRequestedId: null });
      if (!draft) throw err;
      // What could not be saved into the file is there all the same (`CanvasView` shows the draft).
      if (ticket.isCurrent()) set({ activeCanvas: { ...draft.base, id: canvasId } });
    } finally {
      isOver();
    }
  },

  saveCanvas: async (canvas, { base, vaultPath } = {}) => {
    const { client, language, vaultPath: notebook } = get();
    if (!client) return null;
    if (vaultPath !== undefined && vaultPath !== notebook) {
      throw new RpcCallError(translate(language, 'canvasReasonNotebook'), 'other_vault');
    }
    const isShown = () => {
      const { activeCanvas, vaultPath: openNotebook } = get();
      const keyOf = (id: string) => canvasDraftKey(notebook, id);
      return (
        openNotebook === notebook &&
        activeCanvas !== null &&
        keyOf(activeCanvas.id) === keyOf(canvas.id)
      );
    };
    const fromView = get().activeDestination === 'canvas' && isShown();
    const follows = canvasFollowGuard.watch();
    canvasSaveGuard.begin();
    const { canvas: saved } = await client.call('canvas.save', {
      canvas,
      vaultPath: notebook,
      ...(base ? { base } : {}),
      ...(fromView ? { fromView } : {}),
    });
    canvasSaveGuard.begin();
    // (Another board, or notebook, may be open by now, or this one by its other name.)
    if (isShown()) {
      set((state) => ({ activeCanvas: { ...saved, id: state.activeCanvas?.id ?? saved.id } }));
      // The board was read again meanwhile, after a change that this answer may not know of.
      if (!follows.isCurrent()) void get().followCanvas();
    } else if (fromView && get().vaultPath === notebook) {
      // Another board took its place, and may show it in a portal.
      followNotebook(get, notebook);
    }
    return saved;
  },

  followCanvas: async () => {
    const { client, activeCanvas, vaultPath } = get();
    // (Also where no board is open: `loadCanvas` may be reading one.)
    const ticket = canvasFollowGuard.begin();
    if (!client || !activeCanvas) return;
    const shown = canvasLoadGuard.watch();
    let board: CanvasDocument;
    try {
      board = await readCanvas(client, activeCanvas.id);
    } catch (err) {
      // It stays as it was read last. A save that meets the damaged file says so.
      void diagLogEvent(
        'app',
        'warning',
        `the open canvas could not be read again: ${normalizeRpcError(err).message}`,
      );
      return;
    }
    if (!shown.isCurrent() || !ticket.isCurrent() || get().vaultPath !== vaultPath) return;
    // (Another board, asked for before this one was read again, may have taken its place.)
    set(({ activeCanvas: open }) =>
      open?.id === activeCanvas.id && !isSameBoard(open, board) ? { activeCanvas: board } : {},
    );
  },

  setActiveBasePath: (path) => set({ activeBasePath: path }),

  loadConflicts: async () => {
    const { client } = get();
    if (!client) return;
    const ticket = conflictsGuard.begin();
    const res = await client.call('conflicts.list', {});
    if (!ticket.isCurrent()) return;
    set((state) => ({
      conflicts: res.conflicts,
      ...(res.conflicts.length === 0
        ? { syncStatus: normalizeSyncStatus(state.syncStatus, 0) }
        : {}),
    }));
  },

  resolveConflict: async (conflictId, choice, mergedContent) => {
    const { client, conflicts: prevConflicts, activePageId, tabs } = get();
    if (!client) return;
    const targetConflict = prevConflicts.find((c) => c.id === conflictId) ?? null;
    await client.call('conflicts.resolve', {
      conflictId,
      choice,
      ...(mergedContent !== undefined ? { mergedContent } : {}),
    });
    const ticket = conflictsGuard.begin();
    const [list, rawStatus] = await Promise.all([
      client.call('conflicts.list', {}),
      client.call('sync.status', {}),
    ]);
    const normalizedStatus = normalizeSyncStatus(rawStatus, list.conflicts.length);
    set((state) => ({
      ...(ticket.isCurrent() ? { conflicts: list.conflicts, syncStatus: normalizedStatus } : {}),
      ...(state.splitPageId === conflictId ? { splitPageId: null, splitPage: null } : {}),
      stackedPages: state.stackedPages.filter((card) => card.id !== conflictId),
      historyBack: state.historyBack.filter(
        (entry) => !(entry.destination === 'page' && entry.pageId === conflictId),
      ),
      historyForward: state.historyForward.filter(
        (entry) => !(entry.destination === 'page' && entry.pageId === conflictId),
      ),
    }));

    const staleTabs = tabs.filter(
      (tab) => tab.target.destination === 'page' && tab.target.pageId === conflictId,
    );
    for (const staleTab of staleTabs) {
      try {
        const closed = await client.call('tabs.close', { tabId: staleTab.id });
        set({ tabs: closed.tabs, activeTabId: closed.activeTabId });
      } catch {
        // Tab may already have been closed by the backend.
      }
    }

    if (activePageId === conflictId) {
      const resolvedPath = targetConflict?.path?.trim() ?? '';
      const isNavigableNote =
        resolvedPath.length > 0 &&
        resolvedPath !== conflictId &&
        !resolvedPath.startsWith('.brulion/');
      if (isNavigableNote) {
        try {
          await get().openPage(resolvedPath);
        } catch {
          await get().navigate({ destination: 'journal' }, { openTab: false, recordHistory: false });
        }
      } else {
        const currentTabs = get().tabs;
        const nextTab =
          currentTabs.find((tab) => tab.id === get().activeTabId) ?? currentTabs[0];
        const nextTarget = nextTab?.target ?? { destination: 'journal' as const };
        await get().navigate(nextTarget, { openTab: false, recordHistory: false });
      }
    }

    await get().refreshCoreData();
  },

  setAppearance: async (params) => {
    const { client } = get();
    if (!client) return;
    const res = await client.call('theme.setAppearance', params);
    const activeSurface = res.dark
      ? (res.darkSurface ?? get().darkSurface)
      : (res.lightSurface ?? get().lightSurface);
    try {
      if (params.uiFont === '') window.localStorage.removeItem('brulion.fontUi');
      if (params.readingFont === '') window.localStorage.removeItem('brulion.fontReading');
      if (params.monoFont === '') window.localStorage.removeItem('brulion.fontMono');
    } catch {
      // Ignore storage restriction errors.
    }
    applyThemeCssVars(res.cssVars, {
      dark: res.dark,
      outlineStyle: res.outlineStyle,
      reduceMotion: res.reduceMotion,
      surface: activeSurface,
      density: res.density ?? get().density,
      interfaceScale: res.interfaceScale ?? get().interfaceScale,
      uiFont: res.uiFont ?? get().uiFont,
      readingFont: res.readingFont ?? get().readingFont,
      monoFont: res.monoFont ?? get().monoFont,
    });
    const cmdList = await client.call('commands.list', {});
    set((state) => ({
      themeCssVars: res.cssVars,
      dark: res.dark,
      themeMode: res.themeMode ?? state.themeMode,
      newLook: res.newLook,
      accent: res.accent,
      customAccent: res.customAccent ?? state.customAccent,
      lightSurface: res.lightSurface ?? state.lightSurface,
      darkSurface: res.darkSurface ?? state.darkSurface,
      interfaceScale: res.interfaceScale ?? state.interfaceScale,
      density: res.density ?? state.density,
      uiFont: res.uiFont ?? state.uiFont,
      readingFont: res.readingFont ?? state.readingFont,
      monoFont: res.monoFont ?? state.monoFont,
      outlineStyle: res.outlineStyle,
      reduceMotion: res.reduceMotion,
      commands: cmdList.commands,
      settings: state.settings
        ? {
            ...state.settings,
            dark: res.dark,
            themeMode: res.themeMode ?? state.settings.themeMode,
            newLook: res.newLook,
            accent: res.accent,
            customAccent: res.customAccent ?? state.settings.customAccent,
            lightSurface: res.lightSurface ?? state.settings.lightSurface,
            darkSurface: res.darkSurface ?? state.settings.darkSurface,
            interfaceScale: res.interfaceScale ?? state.settings.interfaceScale,
            density: res.density ?? state.settings.density,
            uiFont: res.uiFont ?? state.settings.uiFont,
            readingFont: res.readingFont ?? state.settings.readingFont,
            monoFont: res.monoFont ?? state.settings.monoFont,
            outlineStyle: res.outlineStyle,
            reduceMotion: res.reduceMotion,
          }
        : state.settings,
    }));
    const { activeDestination, activePageId } = get();
    if (activeDestination === 'page' && activePageId) {
      void get().loadPageRichBlocks(activePageId);
    }
  },

  resetLook: async () => {
    const { client } = get();
    if (!client) return;
    let res = await client.call('theme.resetLook', {});
    const resetMode: ThemeMode = res.themeMode ?? 'system';
    if (resetMode === 'system') {
      const osDark = systemPrefersDark();
      if (osDark !== null && osDark !== res.dark) {
        res = await client.call('theme.setAppearance', { themeMode: 'system', dark: osDark });
      }
    }
    try {
      window.localStorage.removeItem('brulion.fontUi');
      window.localStorage.removeItem('brulion.fontReading');
      window.localStorage.removeItem('brulion.fontMono');
      window.localStorage.removeItem(UI_ZOOM_STORAGE_KEY);
    } catch {
      // Ignore storage restriction errors.
    }
    applyThemeCssVars(res.cssVars, {
      dark: res.dark,
      outlineStyle: res.outlineStyle,
      reduceMotion: res.reduceMotion,
      surface: res.dark ? (res.darkSurface ?? 'nocny2') : (res.lightSurface ?? 'papier2'),
      density: res.density ?? 'comfortable',
      interfaceScale: res.interfaceScale ?? 100,
      uiFont: '',
      readingFont: '',
      monoFont: '',
    });
    applyUiZoom(1);
    set({ uiZoom: 1 }); // with the page: the slider can be moved while the commands are awaited
    const cmdList = await client.call('commands.list', {});
    set((state) => ({
      themeCssVars: res.cssVars,
      dark: res.dark,
      themeMode: res.themeMode ?? 'system',
      newLook: res.newLook,
      accent: res.accent,
      customAccent: res.customAccent ?? '',
      lightSurface: res.lightSurface ?? 'papier2',
      darkSurface: res.darkSurface ?? 'nocny2',
      interfaceScale: res.interfaceScale ?? 100,
      density: res.density ?? 'comfortable',
      uiFont: '',
      readingFont: '',
      monoFont: '',
      outlineStyle: res.outlineStyle,
      reduceMotion: res.reduceMotion,
      commands: cmdList.commands,
      settings: state.settings
        ? {
            ...state.settings,
            dark: res.dark,
            themeMode: res.themeMode ?? 'system',
            newLook: res.newLook,
            accent: res.accent,
            customAccent: '',
            lightSurface: res.lightSurface ?? 'papier2',
            darkSurface: res.darkSurface ?? 'nocny2',
            interfaceScale: 100,
            density: 'comfortable',
            uiFont: '',
            readingFont: '',
            monoFont: '',
            outlineStyle: res.outlineStyle,
            reduceMotion: res.reduceMotion,
          }
        : state.settings,
    }));
  },

  loadUiLayout: async () => {
    const { client } = get();
    if (!client) return null;
    const res = await client.call('layout.get', {});
    set({ uiLayout: res, sidebarOpen: !res.sidebarHidden });
    return res;
  },

  updateUiLayout: async (patch) => {
    const { client } = get();
    if (!client) return null;
    const res = await client.call('layout.set', patch);
    set((state) => ({
      uiLayout: res,
      sidebarOpen: patch.sidebarHidden !== undefined ? !res.sidebarHidden : state.sidebarOpen,
    }));
    return res;
  },

  resetUiLayout: async () => {
    const { client } = get();
    if (!client) return null;
    const res = await client.call('layout.reset', {});
    set({ uiLayout: res, sidebarOpen: !res.sidebarHidden });
    return res;
  },

  loadHotkeys: async () => {
    const { client } = get();
    if (!client) return [];
    const res = await client.call('hotkeys.list', {});
    set({ hotkeys: res.bindings });
    return res.bindings;
  },

  setHotkey: async (commandId, keys) => {
    const { client } = get();
    if (!client) return [];
    const res = await client.call('hotkeys.set', {
      commandId,
      keys: keys ?? undefined,
    });
    set({ hotkeys: res.bindings });
    if (typeof window !== 'undefined') {
      window.dispatchEvent(new CustomEvent('brulion-hotkeys-changed'));
    }
    return res.bindings;
  },

  resetAllHotkeys: async () => {
    const { client } = get();
    if (!client) return [];
    const res = await client.call('hotkeys.resetAll', {});
    set({ hotkeys: res.bindings });
    if (typeof window !== 'undefined') {
      window.dispatchEvent(new CustomEvent('brulion-hotkeys-changed'));
    }
    return res.bindings;
  },

  refreshExtensions: async () => {
    const { client } = get();
    if (!client) return;
    const ticket = extensionsGuard.begin();
    const res = await client.call('extensions.list', {});
    if (!ticket.isCurrent()) return;
    set({ extensions: res.extensions, extensionOverlay: res.overlay ?? null });
    await reconcileDisabledExtensionState(client, get, set);
  },

  setBorderlessSheet: (enabled) => {
    try {
      if (typeof window !== 'undefined' && typeof window.localStorage !== 'undefined') {
        window.localStorage.setItem(BORDERLESS_SHEET_STORAGE_KEY, enabled ? 'true' : 'false');
      }
    } catch {
      // Ignore storage quota or private-mode restrictions.
    }
    syncBorderlessSheetAttribute(enabled);
    set({ borderlessSheet: enabled });
  },

  restoreUiZoom: () => {
    const uiZoom = readUiZoom();
    applyUiZoom(uiZoom);
    set({ uiZoom });
  },

  setUiZoom: (zoom) => {
    const uiZoom = clampUiZoom(zoom);
    try {
      window.localStorage.setItem(UI_ZOOM_STORAGE_KEY, String(uiZoom));
    } catch (err) {
      console.warn('zoom: not stored, it holds until the next start', err);
    }
    applyUiZoom(uiZoom);
    set({ uiZoom });
  },

  setArrivedFromPage: (origin) => set({ arrivedFromPage: origin }),
  setPendingCommentQuote: (quote) => set({ pendingCommentQuote: quote }),
  setPendingCommentBlock: (block) => set({ pendingCommentBlock: block }),
  setCommentsBlockFilter: (filter) => set({ commentsBlockFilter: filter }),
  setPendingAgentPrompt: (prompt) => set({ pendingAgentPrompt: prompt }),
  requestInlineEncrypt: (pageId, text) => set({ pendingInlineEncrypt: { pageId, text } }),
  clearPendingInlineEncrypt: () => set({ pendingInlineEncrypt: null }),

  updateSettings: async (patch) => {
    const { client, isDocsVault } = get();
    if (!client) return;
    const prevLang = get().language;
    const prevRemindersEnabled = get().settings?.remindersEnabled;
    const next = await client.call('settings.set', { patch });
    if (typeof document !== 'undefined') {
      document.documentElement.lang = next.language;
    }
    applyEditorSettingsToDom(next);
    const cmdList = await client.call('commands.list', {});
    const widgetRelevantChanged =
      !isDocsVault &&
      (next.language !== prevLang ||
        (prevRemindersEnabled !== undefined && next.remindersEnabled !== prevRemindersEnabled) ||
        patch.remindersEnabled !== undefined);
    const prevVimEnabled = get().vimModeEnabled;
    const nextVimEnabled =
      typeof next.vimMode === 'boolean' ? next.vimMode : prevVimEnabled;
    const vimChanged = prevVimEnabled !== nextVimEnabled;
    set((state) => ({
      ...(widgetRelevantChanged ? { widgetRevision: state.widgetRevision + 1 } : {}),
      settings: next,
      vimModeEnabled: nextVimEnabled,
      ...(vimChanged
        ? {
            vimMode: 'normal',
            vimStatusText: 'NORMAL',
            vimCommandBuffer: '',
            vimMessage: null,
          }
        : {}),
      language: next.language,
      dark: next.dark,
      themeMode: next.themeMode ?? 'system',
      newLook: next.newLook,
      accent: next.accent,
      customAccent: next.customAccent ?? '',
      lightSurface: next.lightSurface ?? 'papier2',
      darkSurface: next.darkSurface ?? 'nocny2',
      interfaceScale: next.interfaceScale ?? 100,
      density: next.density ?? 'comfortable',
      uiFont: next.uiFont ?? '',
      readingFont: next.readingFont ?? '',
      monoFont: next.monoFont ?? '',
      outlineStyle: next.outlineStyle,
      reduceMotion: next.reduceMotion,
      commands: cmdList.commands,
      recentCommandIds: cmdList.recentIds,
    }));
    const languageChanged = next.language !== prevLang;
    if (isDocsVault && languageChanged) {
      await get().openDocsVault({ language: next.language, silent: true });
    } else if (languageChanged) {
      await refreshLocalizedData(client, get, set);
    }
    if (languageChanged && isDesktopTauri(get().platform)) {
      void desktopSaveSettings({ trayLanguage: next.language })
        .then((cfg) => set({ desktopSettings: cfg }))
        .catch(() => {});
    }
    // What the phone's own scheduler and notifications apply: told at once, with the schedule.
    if (
      patch.remindersEnabled !== undefined ||
      patch.alarmRingMinutes !== undefined ||
      patch.snoozeMinutes !== undefined ||
      patch.notifyMissed !== undefined ||
      patch.reminderSound !== undefined ||
      patch.alarmSound !== undefined
    ) {
      void syncAndroidRemindersFromBackend(
        client,
        get().platform,
        next,
        () => get().isDocsVault,
      );
    }
  },

  openVault: async (path) => {
    const { client, vaultPath: openPath } = get();
    // (The same one opened again keeps its keys.)
    const isLost = path.replace(/[\\/]+$/, '') === openPath ? () => false : undefined;
    if (!client || !(await leaveNotebook(isLost))) return false;
    const needsFullHydration = get().settings === null;
    const status = await client.call('vault.open', { path });
    const dayTicket = calendarPickGuard.begin();
    const prevVaultPath = get().vaultPath;
    set({
      ...createVaultScopedResetState(status.path),
      vaultPath: status.path,
      vaultName: status.name,
      recentVaults: status.recentVaults,
      isDocsVault: Boolean(status.isDocsVault),
      previousVaultPath: status.previousVaultPath ?? null,
      vaultSwitcherOpen: false,
      mobileDrawerOpen: false,
    });
    reloadListsOfReopenedVault(prevVaultPath, get);
    if (needsFullHydration) {
      await get().bootstrap(client);
    } else {
      const isRead = await readOpenedNotebook(client, get, set, dayTicket);
      if (isRead && get().activeDestination === 'page') {
        await get().navigate({ destination: 'journal' });
      }
    }
    return true;
  },

  createVault: async (name, path) => {
    const { client } = get();
    if (!client || !(await leaveNotebook())) return false;
    const needsFullHydration = get().settings === null;
    const status = await client.call('vault.create', { name, path });
    const dayTicket = calendarPickGuard.begin();
    set({
      ...createVaultScopedResetState(status.path),
      vaultPath: status.path,
      vaultName: status.name,
      recentVaults: status.recentVaults,
      isDocsVault: false,
      previousVaultPath: null,
      vaultSwitcherOpen: false,
      mobileDrawerOpen: false,
    });
    if (needsFullHydration) {
      await get().bootstrap(client);
    } else {
      if (await readOpenedNotebook(client, get, set, dayTicket)) {
        await get().navigate({ destination: 'journal' });
      } else {
        isJournalBehindLock = true;
      }
    }
    return true;
  },

  deleteVault: async (path, deleteFiles = false) => {
    const { client } = get();
    // (With its files its drafts are deleted, which was asked for. Taken off the list alone, it is
    // left as for another notebook.)
    const isLost = deleteFiles ? () => false : undefined;
    if (!client || (path === get().vaultPath && !(await leaveNotebook(isLost)))) return null;
    const needsFullHydration = get().settings === null;
    const prevActive = get().vaultPath;
    const res = await client.call('vault.delete', { path, deleteFiles });
    if (deleteFiles) forgetNotebookSessionDrafts(res.deletedPath);
    const status = res.status;
    if (!status.open || !status.path) {
      set({
        ...createVaultScopedResetState(''),
        vaultPath: '',
        vaultName: 'Brulion',
        recentVaults: status.recentVaults,
        isDocsVault: false,
        previousVaultPath: null,
        vaultSwitcherOpen: true,
      });
      return res;
    }

    const activeChanged = status.path !== prevActive;
    set({
      ...(activeChanged ? createVaultScopedResetState(status.path) : {}),
      vaultPath: status.path,
      vaultName: status.name,
      recentVaults: status.recentVaults,
      isDocsVault: Boolean(status.isDocsVault),
      previousVaultPath: status.previousVaultPath ?? null,
    });
    if (activeChanged) {
      const dayTicket = calendarPickGuard.begin();
      if (needsFullHydration) {
        await get().bootstrap(client);
      } else {
        const isRead = await readOpenedNotebook(client, get, set, dayTicket);
        if (isRead && get().activeDestination === 'page') {
          await get().navigate({ destination: 'journal' });
        }
      }
    }
    return res;
  },

  openDocsVault: async (options) => {
    const { client } = get();
    if (!client || !(await leaveNotebook())) return;
    const needsFullHydration = get().settings === null;
    const wasInDocs = get().isDocsVault;
    const enteringDocs = !wasInDocs || !options?.toggle;
    if (enteringDocs) {
      docsVaultTransitionInFlight = true;
    }
    androidReminderSyncGuard.invalidate();
    try {
      const res = await client.call('vault.openDocs', {
        toggle: Boolean(options?.toggle),
        language: options?.language,
      });
      const status = res.status;
      if (!status.open || !status.path) {
        resetCoreRefreshCoordination();
        set({
          ...createVaultScopedResetState(''),
          vaultPath: '',
          vaultName: 'Brulion',
          recentVaults: status.recentVaults,
          isDocsVault: false,
          previousVaultPath: null,
          vaultSwitcherOpen: true,
          mobileDrawerOpen: false,
          paletteOpen: false,
        });
        docsVaultTransitionInFlight = false;
        return;
      }

      resetCoreRefreshCoordination();
      const dayTicket = calendarPickGuard.begin();
      const prevVaultPath = get().vaultPath;
      set({
        ...createVaultScopedResetState(status.path),
        vaultPath: status.path,
        vaultName: status.name,
        recentVaults: status.recentVaults,
        isDocsVault: res.isDocsVault,
        previousVaultPath: res.previousVaultPath ?? null,
        vaultSwitcherOpen: false,
        mobileDrawerOpen: false,
        paletteOpen: false,
      });
      reloadListsOfReopenedVault(prevVaultPath, get);
      docsVaultTransitionInFlight = false;

      let isRead = true;
      if (needsFullHydration) {
        await get().bootstrap(client);
      } else {
        isRead = await readOpenedNotebook(client, get, set, dayTicket);
      }

      if (res.isDocsVault && res.welcomePageId) {
        await get().openPage(res.welcomePageId);
      } else if (!isRead) {
        isJournalBehindLock = true;
      } else if (!res.isDocsVault) {
        await get().navigate({ destination: 'journal' });
      }

      if (!options?.silent) {
        const lang = get().language;
        if (res.isDocsVault && !wasInDocs) {
          get().pushToast({
            id: `docs-open-${Date.now()}`,
            message: translate(lang, 'docsOpenedToast'),
            tone: 'neutral',
          });
        } else if (!res.isDocsVault && wasInDocs) {
          get().pushToast({
            id: `docs-return-${Date.now()}`,
            message: translate(lang, 'docsReturnedToast'),
            tone: 'success',
          });
        }
      }
    } catch (err) {
      get().pushToast({
        id: `docs-error-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    } finally {
      docsVaultTransitionInFlight = false;
    }
  },

  toggleDocsVault: async () => {
    await get().openDocsVault({ toggle: true });
  },

  // A replace, its preview and its undo are of the notebook they were asked for: the shell answers
  // for the one that is open when the call arrives, so none is sent, and no answer is passed on,
  // once another was opened (which can happen while the open editors are saved).
  previewReplace: async (params) => {
    const { client, vaultPath: expectedVaultPath } = get();
    const nothing = { totalMatches: 0, files: [] };
    if (!client) return nothing;
    await saveOpenEditors();
    if (get().vaultPath !== expectedVaultPath) return nothing;
    const res = await client.call('replace.preview', params);
    return get().vaultPath === expectedVaultPath ? res : nothing;
  },

  applyReplace: async (params) => {
    const { client, vaultPath: expectedVaultPath } = get();
    if (!client) return null;
    await saveOpenEditors();
    if (get().vaultPath !== expectedVaultPath) return null;
    const res = await client.call('replace.apply', params);
    if (get().vaultPath !== expectedVaultPath) return null;
    await get().refreshCoreData();
    return get().vaultPath === expectedVaultPath ? res : null;
  },

  undoReplace: async (token) => {
    const { client, vaultPath: expectedVaultPath } = get();
    if (!client) return null;
    await saveOpenEditors();
    if (get().vaultPath !== expectedVaultPath) return null;
    const res = await client.call('replace.undo', { token });
    if (get().vaultPath !== expectedVaultPath) return null;
    await get().refreshCoreData();
    return get().vaultPath === expectedVaultPath ? res : null;
  },

  loadAttachments: async (kind, query) => {
    const { client, vaultPath: expectedVaultPath, attachmentsKind, attachmentsQuery } = get();
    if (!client) return;
    const nextKind = kind ?? attachmentsKind;
    const nextQuery = query ?? attachmentsQuery;
    set({ attachmentsKind: nextKind, attachmentsQuery: nextQuery });
    const ticket = attachmentsLoadGuard.begin();
    // An answer (or a failure) that finds a newer request in charge, or another notebook open, is
    // dropped: the list shown is always that of the filter and the query in the state.
    const current = () =>
      ticket.isCurrent() && get().vaultPath === expectedVaultPath;
    let res: AttachmentsListResult;
    try {
      res = await client.call('attachments.list', { kind: nextKind, query: nextQuery });
    } catch (err) {
      if (!current()) return;
      set({ attachmentsHydrated: true });
      throw err;
    }
    if (!current()) return;
    set({
      attachments: res.items,
      attachmentsTotalBytes: res.totalBytes,
      attachmentsHydrated: true,
    });
  },

  loadLockStatus: async () => {
    const { client } = get();
    if (!client) return;
    const asked = askLock();
    const status = await client.call('lock.status', {});
    set((state) => ({ lockStatus: answeredLock(state, asked, status) }));
  },

  lockVault: async () => {
    const { client } = get();
    if (!client) return;
    cancelPendingDerivedRefresh(true);
    await flushActiveEditsBeforeLock();
    cancelPendingDerivedRefresh(true);
    const asked = askLock();
    const res = await client.call('lock.lock', {});
    textLocked();
    if (res.locked) extTimersGuard.invalidate();
    set((state) => {
      const boardPatch = res.locked ? lockDrawingBoard(state) : null;
      const nextToasts = boardPatch
        ? clearExtensionNotifyToasts(boardPatch.toasts ?? state.toasts)
        : undefined;
      return {
        ...scrubLockedNotes(state, locksEveryEncryptedNote, true, 0),
        ...boardPatch,
        ...(nextToasts !== undefined ? { toasts: nextToasts } : {}),
        ...(res.locked ? clearExtensionTimersPatch(state) : {}),
        ...(res.locked ? { flashcardsUndoSteps: [] } : {}),
        lockStatus: answeredLock(state, asked, {
          ...state.lockStatus,
          locked: res.locked,
          keyringCount: 0,
        }),
        paletteOpen: false,
        switcherOpen: false,
        shortcutsOpen: false,
        componentGalleryOpen: false,
        conflictModalOpen: false,
        vaultSwitcherOpen: false,
        globalReplaceOpen: false,
        notificationsOpen: false,
        maintenanceModalOpen: false,
        templatePickerOpen: false,
        appLockModalOpen: false,
        mobileDrawerOpen: false,
        mobileInspectorOpen: false,
      };
    });
  },

  unlockVault: async (passphrase, options) => {
    const { client } = get();
    if (!client) {
      return { unlocked: false, retryAfterMs: 0, failedAttempts: 0 };
    }
    const act = askLock();
    const res = await client.call('lock.unlock', {
      passphrase,
      ...(options?.biometricVerified ? { biometricVerified: true } : {}),
    });
    if (res.unlocked) {
      openedLock('unlocked', act);
      lastLockActivityAt = Date.now();
    }
    await readAppLock(get, set);
    return res;
  },

  configureAppLock: async (params) => {
    const { client } = get();
    if (!client) return { ok: false, error: 'Client not ready' };
    try {
      const asked = askLock();
      // (No `openedLock`: the shell refuses this while it is locked, so it never opens the app.)
      const status = await client.call('lock.configure', params);
      set((state) => ({ lockStatus: answeredLock(state, asked, status) }));
      // An answer to a later question came first, and may not know of this change yet.
      if (asked < lockOrder.status) await get().loadLockStatus();
      return { ok: true };
    } catch (err) {
      const norm = normalizeRpcError(err);
      return { ok: false, error: norm.message };
    }
  },

  reportLockActivity: async (event) => {
    const { client } = get();
    if (!client) return;
    let toldNow = () => {};
    if (event === 'background') leavingTold = new Promise((resolve) => (toldNow = resolve));
    // (A return the shell hears of first locks nothing, and the leaving told after it leaves the
    // app in the background for good: no idle lock.)
    if (event === 'foreground') await settleWithin([leavingTold], 1500);
    try {
      const { locked: prevLocked, idleTimeoutMinutes, lockOnBackground } = get().lockStatus;
      if (event === 'activity' || event === 'foreground') lastLockActivityAt = Date.now();
      // An app that locks in the background does so before it is in front again; a tick locks it
      // when the user has been away for the time set. (A second's grace: the two clocks are not
      // one.)
      const idleMs = Date.now() - lastLockActivityAt;
      if (
        !prevLocked &&
        ((event === 'background' && lockOnBackground) ||
          (event === 'tick' && idleTimeoutMinutes > 0 && idleMs >= idleTimeoutMinutes * 60_000 - 1000))
      ) {
        await flushActiveEditsBeforeLock();
      }
      const asked = askLock();
      const status = await client.call('lock.activity', { event });
      set((state) => shownLockStatus(state, asked, status));
    } catch {
      // Best-effort idle/background activity reporting; never interrupt user input.
    } finally {
      toldNow();
    }
  },

  askEncryptedNotesLock: async () => {
    const { client } = get();
    if (!client) return;
    try {
      const asked = askLock();
      const status = await client.call('lock.activity', {
        event: 'encryptedNotes',
        ...encryptedTextUse(),
      });
      set((state) => shownLockStatus(state, asked, status));
      // `encryption.locked` tells of a lock; an answer that was on its way then may have put a
      // text back since. What the shell says is locked is not shown.
      if (status.encryptedNotesOpen) return;
      await notesLockShown;
      if (asked > lockOrder.opened && showsEncryptedText(get())) {
        await flushEditsOfLockedNotes();
        await showNotesLocked(get, set, asked, status, 'hide');
      }
    } catch (err) {
      // Asked again with the next use, or when the window comes to the front.
      const reason = normalizeRpcError(err).message;
      void diagLogEvent('app', 'warning', `the encrypted notes' time was not asked for: ${reason}`);
    }
  },

  loadPageEncryptionStatus: async (pageId) => {
    const { client } = get();
    if (!client) return;
    try {
      const asked = askLock();
      const status = await client.call('encryption.status', { pageId });
      if (get().activePageId === pageId) {
        set((state) => ({
          activePageEncryption: status,
          lockStatus: answeredLock(state, asked, status),
        }));
      }
    } catch {
      if (get().activePageId === pageId) {
        set({ activePageEncryption: null });
      }
    }
  },

  unlockEncryptedNote: async (pageId, password) => {
    const { client } = get();
    if (!client) return { ok: false, keyringCount: 0, error: 'Client not ready' };
    const act = askLock();
    const res = await client.call('encryption.unlockNote', { pageId, password });
    if (res.ok) openedLock('opened', act);
    if (res.ok && res.page) {
      const asked = askLock();
      const [outline, richBlocks, statsRes, encStatus] = await Promise.all([
        client.call('page.outline', { pageId }).catch(() => ({ items: [] })),
        client.call('page.richBlocks', { pageId }).catch(() => null),
        client.call('stats.summary', { pageId }).catch(() => null),
        client.call('encryption.status', { pageId }).catch(() => null),
      ]);
      // (It locked again before all of it was read.)
      set((state) => {
        if (state.lockStatus.locked || lockedSince(res.page!.id, act)) return state;
        const lockStatus = answeredLock(state, asked, encStatus ?? res);
        if (lockStatus.keyringCount === 0) return { lockStatus };
        return {
          activePage: state.activePageId === pageId ? res.page! : state.activePage,
          splitPage: state.splitPageId === pageId ? res.page! : state.splitPage,
          activePageOutline:
            state.activePageId === pageId ? outline.items : state.activePageOutline,
          activePageRichBlocks:
            state.activePageId === pageId ? richBlocks : state.activePageRichBlocks,
          activePageStats:
            state.activePageId === pageId
              ? (statsRes?.page ?? state.activePageStats)
              : state.activePageStats,
          activePageEncryption:
            state.activePageId === pageId ? encStatus : state.activePageEncryption,
          lockStatus,
        };
      });
    }
    return res;
  },

  lockEncryptedNote: async (pageId) => {
    const { client } = get();
    if (!client) return;
    await flushActiveEditsBeforeLock();
    const asked = askLock();
    const res = await client.call('encryption.lockNote', pageId ? { pageId } : {});
    await showNotesLocked(get, set, asked, res, 'drop by hand', pageId);
  },

  encryptNote: async (pageId, password, hint) => {
    const { client } = get();
    if (!client) {
      return { ok: false, pageId, path: pageId, error: 'Client not ready' };
    }
    try {
      const act = askLock();
      const res = await client.call('encryption.encryptNote', {
        pageId,
        password,
        ...(hint?.trim() ? { hint: hint.trim() } : {}),
      });
      if (res.ok) openedLock('opened', act);
      await showConvertedNote(client, res, get, set);
      return res;
    } catch (err) {
      const norm = normalizeRpcError(err);
      return { ok: false, pageId, path: pageId, error: norm.message };
    }
  },

  decryptNotePermanently: async (pageId, password) => {
    const { client } = get();
    if (!client) {
      return { ok: false, pageId, path: pageId, error: 'Client not ready' };
    }
    try {
      const { vaultPath } = get();
      const res = await client.call('encryption.decryptNotePermanently', { pageId, password });
      if (res.ok) releaseCaptureDrafts({ vaultPath, pageId });
      await showConvertedNote(client, res, get, set);
      return res;
    } catch (err) {
      const norm = normalizeRpcError(err);
      return { ok: false, pageId, path: pageId, error: norm.message };
    }
  },

  encryptInlinePassage: async (params) => {
    const { client } = get();
    if (!client) return null;
    const act = askLock();
    const res = await client.call('encryption.encryptInline', params);
    if (res.ok) {
      openedPassage(get, act);
      const asked = askLock();
      const encStatus = await client
        .call('encryption.status', { pageId: params.pageId })
        .catch(() => null);
      set((state) => ({
        activePage: state.activePageId === params.pageId ? res.page : state.activePage,
        activePageEncryption:
          state.activePageId === params.pageId ? encStatus : state.activePageEncryption,
        lockStatus: answeredLock(state, asked, encStatus),
      }));
      await get().refreshCoreData();
    }
    return res;
  },

  decryptInlinePassage: async (params) => {
    const { client } = get();
    if (!client) return { ok: false, error: 'Client not ready' };
    const act = askLock();
    const res = await client.call('encryption.decryptInline', params);
    if (res.ok) {
      openedPassage(get, act);
      const asked = askLock();
      const encStatus = await client
        .call('encryption.status', { pageId: params.pageId })
        .catch(() => null);
      set((state) => ({
        activePage: res.page && state.activePageId === params.pageId ? res.page : state.activePage,
        activePageEncryption:
          state.activePageId === params.pageId ? encStatus : state.activePageEncryption,
        lockStatus: answeredLock(state, asked, encStatus),
      }));
      if (res.page) {
        await get().refreshCoreData();
      }
    }
    return res;
  },

  loadNotifications: async () => {
    const { client, vaultPath: expectedVaultPath } = get();
    if (!client) return;
    const res = await client.call('notifications.list', {});
    if (get().vaultPath !== expectedVaultPath) return;
    set({
      notifications: res.items,
      notificationsUnreadCount: res.unreadCount,
    });
  },

  markAllNotificationsRead: async () => {
    const { client } = get();
    if (!client) return;
    const res = await client.call('notifications.markAllRead', {});
    set((state) => ({
      notificationsUnreadCount: res.unreadCount,
      notifications: state.notifications.map((n) => ({ ...n, read: true })),
    }));
  },

  loadTrash: async () => {
    const { client } = get();
    if (!client) return;
    const res = await client.call('trash.list', {});
    set({ trashItems: res.items });
  },

  restoreTrashItem: async (trashPath) => {
    const { client, language } = get();
    if (!client) return;
    const res = await client.call('trash.restore', { trashPath });
    await Promise.all([get().loadTrash(), get().refreshCoreData()]);
    get().pushToast({
      id: `trash-restore-${Date.now()}`,
      message: translate(language, 'lifecycleTrashRestoredToast', { path: res.restoredPath }),
      tone: 'success',
    });
  },

  deleteTrashPermanent: async (trashPath) => {
    const { client, language } = get();
    if (!client) return;
    await client.call('trash.deletePermanent', { trashPath });
    await get().loadTrash();
    get().pushToast({
      id: `trash-perm-${Date.now()}`,
      message: translate(language, 'lifecycleTrashDeletedToast'),
      tone: 'neutral',
    });
  },

  emptyTrash: async () => {
    const { client, language } = get();
    if (!client) return;
    const res = await client.call('trash.empty', {});
    set({ trashItems: [] });
    get().pushToast({
      id: `trash-empty-${Date.now()}`,
      message: translate(language, 'lifecycleTrashEmptiedToast', { count: res.removedCount }),
      tone: 'neutral',
    });
  },

  loadPageHistory: async (pageId) => {
    const { client } = get();
    if (!client) return;
    const res = await client.call('history.list', { pageId });
    set({ pageHistory: res.entries, activeHistoryRead: null });
    const first = res.entries[0];
    if (first) {
      await get().readPageHistorySnapshot(pageId, first.id);
    }
  },

  readPageHistorySnapshot: async (pageId, snapshotId) => {
    const { client } = get();
    if (!client) return;
    const res = await client.call('history.read', { pageId, snapshotId });
    set({ activeHistoryRead: res });
  },

  restorePageHistorySnapshot: async (pageId, snapshotId) => {
    const { client, language } = get();
    if (!client) return;
    const restored = await client.call('history.restore', { pageId, snapshotId });
    const [backlinks, outline, richBlocks, statsRes] = await Promise.all([
      client.call('page.backlinks', { pageId: restored.id }),
      client.call('page.outline', { pageId: restored.id }),
      client.call('page.richBlocks', { pageId: restored.id }).catch(() => null),
      client.call('stats.summary', { pageId: restored.id }).catch(() => null),
    ]);
    set((state) => ({
      ...nextWidgetRevisionPatch(state),
      activePage: restored,
      activePageId: restored.id,
      activePageBacklinks: backlinks,
      activePageOutline: outline.items,
      activePageRichBlocks: richBlocks,
      activePageStats: statsRes?.page ?? state.activePageStats,
      vaultStats: statsRes?.vault ?? state.vaultStats,
    }));
    await get().loadPageHistory(restored.id);
    get().pushToast({
      id: `history-restore-${Date.now()}`,
      message: translate(language, 'lifecycleHistoryRestoredToast'),
      tone: 'success',
    });
  },

  clearActiveHistoryRead: () => set({ activeHistoryRead: null }),

  loadCleanupScan: async () => {
    const { client, vaultPath } = get();
    if (!client) return;
    const scan = ++cleanupScanNumber;
    const res = await client.call('cleanup.scan', {});
    // An answer about another notebook, or one a later scan has overtaken, is not shown.
    if (scan !== cleanupScanNumber || get().client !== client || get().vaultPath !== vaultPath) return;
    set({ cleanupScan: res });
  },

  trashCleanupItems: async (paths, evenIfUncertain) => {
    const { client, language, vaultPath } = get();
    if (!client || paths.length === 0) return true;
    // A link typed a moment ago counts too: the shell looks at what is saved.
    await settleWithin(flushActiveEdits(), 3000);
    // (The files are of the notebook they were chosen in, not of one opened meanwhile.)
    if (get().client !== client || get().vaultPath !== vaultPath) return true;
    const res = await client.call('cleanup.trash', { paths, evenIfUncertain });
    await Promise.all([get().loadCleanupScan(), get().loadTrash(), get().refreshCoreData()]);
    if (res.trashedCount > 0) {
      get().pushToast({
        id: `cleanup-trash-${Date.now()}`,
        message: translatePlural(language, 'lifecycleCleanupTrashedToast', res.trashedCount),
        tone: 'success',
      });
    }
    if (res.failedPaths.length > 0) {
      get().pushToast({
        id: `cleanup-failed-${Date.now()}`,
        message: translatePlural(language, 'lifecycleCleanupFailedToast', res.failedPaths.length),
        tone: 'danger',
      });
    }
    if (res.keptPaths.length > 0) {
      get().pushToast({
        id: `cleanup-kept-${Date.now()}`,
        message: translatePlural(language, 'lifecycleCleanupKeptToast', res.keptPaths.length),
        tone: 'warning',
      });
    }
    return !res.needsConfirmation;
  },

  loadPeriodicNotes: async (period) => {
    const { client } = get();
    if (!client) return;
    const res = await client.call('periodic.list', period ? { period } : {});
    set({ periodicNotes: res });
  },

  openPeriodicNote: async (period, date) => {
    const { client } = get();
    if (!client) return;
    const res = await client.call('periodic.open', date ? { period, date } : { period });
    await Promise.all([get().loadPeriodicNotes(), get().refreshCoreData()]);
    await get().navigate({
      destination: 'page',
      pageId: res.pageId,
      originTitle: translate(get().language, 'navJournal'),
      originTarget: { destination: 'journal' },
    });
  },

  loadTemplates: async () => {
    const { client } = get();
    if (!client) return;
    const res = await client.call('templates.list', {});
    set({ templates: res.templates });
  },

  createPageFromTemplate: async (templatePath, title, folder) => {
    const { client, language } = get();
    if (!client) return;
    // (As in `createPage`. Whoever stays is back with the text.)
    const leave = leaveSources(isInMainView);
    if (leave !== true && !(await leave)) {
      set({ templatePickerOpen: false });
      return;
    }
    const res = await client.call('templates.createPage', {
      templatePath,
      title,
      ...(folder ? { folder } : {}),
    });
    set({ templatePickerOpen: false });
    await get().refreshCoreData();
    await get().navigate({ destination: 'page', pageId: res.pageId });
    get().pushToast({
      id: `tpl-create-${Date.now()}`,
      message: translate(language, 'lifecycleTemplatesCreatedToast', { title }),
      tone: 'success',
    });
  },

  saveTemplateFromPage: async (pageId, templateName) => {
    const { client, language } = get();
    if (!client) return false;
    const res = await client.call('templates.saveFromPage', { pageId, templateName });
    await get().loadTemplates();
    get().pushToast({
      id: `tpl-save-${Date.now()}`,
      message: translate(language, 'lifecycleTemplatesSavedToast', { name: res.name }),
      tone: 'success',
    });
    return true;
  },

  loadStatsSummary: async (pageId) => {
    const { client } = get();
    if (!client) return;
    const res = await client.call('stats.summary', pageId ? { pageId } : {});
    set((state) => ({
      activePageStats: pageId ? (res.page ?? null) : state.activePageStats,
      vaultStats: res.vault,
    }));
  },

  setActivePageStats: (stats) => set({ activePageStats: stats }),

  loadPageQr: async (pageId, options) => {
    const { client } = get();
    if (!client) return;
    const res = await client.call('page.qr', {
      pageId,
      ...(options?.blockIndex !== undefined ? { blockIndex: options.blockIndex } : {}),
      ...(options?.format ? { format: options.format } : {}),
    });
    set({ pageQr: res });
  },

  encodeQrText: async (title, text) => {
    const { client } = get();
    if (!client) return null;
    return client.call('qr.encode', { title, text });
  },

  receiveQrText: async (params) => {
    const { client } = get();
    if (!client) return null;
    const res = await client.call('qr.receive', params);
    await get().refreshCoreData();
    return res;
  },

  analyzeCsvMemory: async (params) => {
    const { client } = get();
    if (!client) return null;
    return client.call('io.analyzeCsv', params);
  },

  importMemoryFiles: async (params) => {
    const { client } = get();
    if (!client) return null;
    const res = await client.call('io.importFiles', params);
    if (!res.dryRun && (res.importedPages > 0 || res.importedAssets > 0)) {
      await get().refreshCoreData();
    }
    return res;
  },

  exportSinglePage: async (params) => {
    const { client } = get();
    if (!client) return null;
    return client.call('io.exportPage', params);
  },

  clearPageQr: () => set({ pageQr: null }),

  toggleSidebar: () => set((s) => ({ sidebarOpen: !s.sidebarOpen })),
  toggleInspector: () =>
    set((s) => {
      const next = !s.inspectorOpen;
      return {
        inspectorOpen: next,
        chatSidePaneOpen: next ? false : s.chatSidePaneOpen,
      };
    }),
  toggleStackedTabs: () => set((s) => ({ stackedTabs: !s.stackedTabs })),
  toggleSplitDirection: () =>
    set((s) => ({
      splitDirection: s.splitDirection === 'vertical' ? 'horizontal' : 'vertical',
    })),
  setRestrictedMode: (enabled) => {
    try {
      if (typeof window !== 'undefined' && typeof window.localStorage !== 'undefined') {
        window.localStorage.setItem(RESTRICTED_MODE_STORAGE_KEY, enabled ? 'true' : 'false');
      }
    } catch {
      // Ignore storage quota or private-mode restrictions.
    }
    set({ restrictedMode: enabled });
    get().followLuauExtensions();
  },
  setInspectorTab: (tab) => set({ inspectorTab: tab }),
  toggleFocusMode: () => set((s) => ({ focusMode: !s.focusMode })),
  setFocusMode: (on) => set({ focusMode: on }),
  setMobileDrawerOpen: (open) => set({ mobileDrawerOpen: open }),
  setMobileInspectorOpen: (open) => set({ mobileInspectorOpen: open }),
  setPaletteOpen: (open) =>
    set((s) => ({
      paletteOpen: open,
      switcherOpen: open ? false : s.switcherOpen,
      shortcutsOpen: open ? false : s.shortcutsOpen,
      conflictModalOpen: open ? false : s.conflictModalOpen,
      vaultSwitcherOpen: open ? false : s.vaultSwitcherOpen,
      globalReplaceOpen: open ? false : s.globalReplaceOpen,
      notificationsOpen: open ? false : s.notificationsOpen,
      maintenanceModalOpen: open ? false : s.maintenanceModalOpen,
      templatePickerOpen: open ? false : s.templatePickerOpen,
      themePagesModalOpen: open ? false : s.themePagesModalOpen,
      drawingBoardOpen: open ? false : s.drawingBoardOpen,
    })),
  setSwitcherOpen: (open) =>
    set((s) => ({
      switcherOpen: open,
      paletteOpen: open ? false : s.paletteOpen,
      shortcutsOpen: open ? false : s.shortcutsOpen,
      conflictModalOpen: open ? false : s.conflictModalOpen,
      vaultSwitcherOpen: open ? false : s.vaultSwitcherOpen,
      globalReplaceOpen: open ? false : s.globalReplaceOpen,
      notificationsOpen: open ? false : s.notificationsOpen,
      maintenanceModalOpen: open ? false : s.maintenanceModalOpen,
      templatePickerOpen: open ? false : s.templatePickerOpen,
      themePagesModalOpen: open ? false : s.themePagesModalOpen,
      drawingBoardOpen: open ? false : s.drawingBoardOpen,
    })),
  setShortcutsOpen: (open) =>
    set((s) => ({
      shortcutsOpen: open,
      paletteOpen: open ? false : s.paletteOpen,
      switcherOpen: open ? false : s.switcherOpen,
      conflictModalOpen: open ? false : s.conflictModalOpen,
      vaultSwitcherOpen: open ? false : s.vaultSwitcherOpen,
      globalReplaceOpen: open ? false : s.globalReplaceOpen,
      notificationsOpen: open ? false : s.notificationsOpen,
    })),
  setConflictModalOpen: (open) =>
    set((s) => ({
      conflictModalOpen: open,
      paletteOpen: open ? false : s.paletteOpen,
      switcherOpen: open ? false : s.switcherOpen,
      shortcutsOpen: open ? false : s.shortcutsOpen,
      vaultSwitcherOpen: open ? false : s.vaultSwitcherOpen,
      globalReplaceOpen: open ? false : s.globalReplaceOpen,
      notificationsOpen: open ? false : s.notificationsOpen,
    })),
  setVaultSwitcherOpen: (open) =>
    set((s) => ({
      vaultSwitcherOpen: open,
      paletteOpen: open ? false : s.paletteOpen,
      switcherOpen: open ? false : s.switcherOpen,
      shortcutsOpen: open ? false : s.shortcutsOpen,
      conflictModalOpen: open ? false : s.conflictModalOpen,
      globalReplaceOpen: open ? false : s.globalReplaceOpen,
      notificationsOpen: open ? false : s.notificationsOpen,
      mobileDrawerOpen: open ? false : s.mobileDrawerOpen,
    })),
  setFolderModal: (modal) =>
    set((s) => ({
      folderModal: modal,
      paletteOpen: modal ? false : s.paletteOpen,
      switcherOpen: modal ? false : s.switcherOpen,
      shortcutsOpen: modal ? false : s.shortcutsOpen,
      conflictModalOpen: modal ? false : s.conflictModalOpen,
      vaultSwitcherOpen: modal ? false : s.vaultSwitcherOpen,
      globalReplaceOpen: modal ? false : s.globalReplaceOpen,
      notificationsOpen: modal ? false : s.notificationsOpen,
      mobileDrawerOpen: modal ? false : s.mobileDrawerOpen,
    })),
  setGlobalReplaceOpen: (open) =>
    set((s) => ({
      globalReplaceOpen: open,
      paletteOpen: open ? false : s.paletteOpen,
      switcherOpen: open ? false : s.switcherOpen,
      shortcutsOpen: open ? false : s.shortcutsOpen,
      conflictModalOpen: open ? false : s.conflictModalOpen,
      vaultSwitcherOpen: open ? false : s.vaultSwitcherOpen,
      notificationsOpen: open ? false : s.notificationsOpen,
    })),
  setNotificationsOpen: (open) =>
    set((s) => ({
      notificationsOpen: open,
      paletteOpen: open ? false : s.paletteOpen,
      switcherOpen: open ? false : s.switcherOpen,
      shortcutsOpen: open ? false : s.shortcutsOpen,
      conflictModalOpen: open ? false : s.conflictModalOpen,
      vaultSwitcherOpen: open ? false : s.vaultSwitcherOpen,
      globalReplaceOpen: open ? false : s.globalReplaceOpen,
      maintenanceModalOpen: open ? false : s.maintenanceModalOpen,
      templatePickerOpen: open ? false : s.templatePickerOpen,
    })),
  setMaintenanceModalOpen: (open) =>
    set((s) => ({
      maintenanceModalOpen: open,
      paletteOpen: open ? false : s.paletteOpen,
      switcherOpen: open ? false : s.switcherOpen,
      shortcutsOpen: open ? false : s.shortcutsOpen,
      conflictModalOpen: open ? false : s.conflictModalOpen,
      vaultSwitcherOpen: open ? false : s.vaultSwitcherOpen,
      globalReplaceOpen: open ? false : s.globalReplaceOpen,
      notificationsOpen: open ? false : s.notificationsOpen,
      templatePickerOpen: open ? false : s.templatePickerOpen,
    })),
  openMaintenanceTab: async (tab) => {
    set({
      maintenanceModalOpen: true,
      maintenanceModalTab: tab,
      paletteOpen: false,
      switcherOpen: false,
      shortcutsOpen: false,
      componentGalleryOpen: false,
      conflictModalOpen: false,
      vaultSwitcherOpen: false,
      globalReplaceOpen: false,
      notificationsOpen: false,
      templatePickerOpen: false,
      appLockModalOpen: false,
      themePagesModalOpen: false,
      drawingBoardOpen: false,
      writingDialog: null,
    });
    if (tab === 'backups') {
      await get().loadBackups();
    } else if (tab === 'trash') {
      await get().loadTrash();
    } else if (tab === 'cleanup') {
      await get().loadCleanupScan();
    } else if (tab === 'stats') {
      await get().loadStatsSummary(get().activePageId ?? undefined);
    }
  },
  setTemplatePickerOpen: (open) =>
    set((s) => ({
      templatePickerOpen: open,
      paletteOpen: open ? false : s.paletteOpen,
      switcherOpen: open ? false : s.switcherOpen,
      shortcutsOpen: open ? false : s.shortcutsOpen,
      conflictModalOpen: open ? false : s.conflictModalOpen,
      vaultSwitcherOpen: open ? false : s.vaultSwitcherOpen,
      globalReplaceOpen: open ? false : s.globalReplaceOpen,
      notificationsOpen: open ? false : s.notificationsOpen,
      maintenanceModalOpen: open ? false : s.maintenanceModalOpen,
      appLockModalOpen: open ? false : s.appLockModalOpen,
    })),
  setAppLockModalOpen: (open) =>
    set((s) => ({
      appLockModalOpen: open,
      paletteOpen: open ? false : s.paletteOpen,
      switcherOpen: open ? false : s.switcherOpen,
      shortcutsOpen: open ? false : s.shortcutsOpen,
      conflictModalOpen: open ? false : s.conflictModalOpen,
      vaultSwitcherOpen: open ? false : s.vaultSwitcherOpen,
      globalReplaceOpen: open ? false : s.globalReplaceOpen,
      notificationsOpen: open ? false : s.notificationsOpen,
      maintenanceModalOpen: open ? false : s.maintenanceModalOpen,
      templatePickerOpen: open ? false : s.templatePickerOpen,
      themePagesModalOpen: open ? false : s.themePagesModalOpen,
      drawingBoardOpen: open ? false : s.drawingBoardOpen,
    })),

  // Wave 9: Split View, Natural Dates, Vim Mode, Comments, Custom Themes & Interactive SVG Drawings
  openInSplitPane: async (pageId) => {
    const { client, attachments, vaultPath: expectedVaultPath } = get();
    if (!client) return;
    if (
      DRAWING_FILE_RE.test(stripPageTargetFragment(pageId)) ||
      resolveSpecialFileRoute(pageId, attachments) !== null
    ) {
      await get().openPage(pageId);
      return;
    }
    const ticket = splitPaneGuard.begin();
    try {
      const asked = askLock();
      const page = await client.call('page.read', { pageId });
      if (!ticket.isCurrent() || get().vaultPath !== expectedVaultPath) return;
      const leave = page.id === get().splitPageId || leaveSources(isInSplitPane);
      if (leave !== true && !(await leave)) return;
      if (!ticket.isCurrent() || get().vaultPath !== expectedVaultPath) return;
      set((state) => {
        if (!ticket.isCurrent() || state.vaultPath !== expectedVaultPath) return state;
        return {
          splitPageId: page.id,
          splitPage: withoutLockedText(state, page, asked),
        };
      });
    } catch {
      // Ignore if page no longer exists.
    }
  },
  closeSplitPane: async () => {
    const leave = leaveSources(isInSplitPane);
    if (leave !== true && !(await leave)) return false;
    splitPaneGuard.invalidate();
    set({ splitPageId: null, splitPage: null });
    return true;
  },

  swapSplitPane: async () => {
    const swapped = () => {
      const { activePage, splitPageId } = get();
      if (!activePage?.id || !splitPageId || activePage.id === splitPageId) return null;
      return { activePage, splitPageId };
    };
    if (!swapped()) return;
    const leave = leaveSources();
    if (leave !== true && !(await leave)) return;
    const panes = swapped();
    if (!panes) return;
    const { activePage, splitPageId } = panes;
    const oldMainPage = activePage;
    const oldMainId = activePage.id;
    const oldSplitId = splitPageId;
    splitPaneGuard.invalidate();
    set({ splitPageId: oldMainId, splitPage: oldMainPage });
    await get().openPage(oldSplitId);
  },

  pushToSidebarStack: async (pageIdOrTitle) => {
    const { client, tree, vaultPath: expectedVaultPath } = get();
    const raw = pageIdOrTitle.trim();
    if (!client || !raw) return;

    const cleanedTarget = wikiLinkPagePart(raw) || raw;
    const pages = tree?.folders.flatMap((folder) => folder.pages) ?? [];
    const lowerRaw = raw.toLowerCase();
    const lowerTarget = cleanedTarget.toLowerCase();
    const normalizedTarget = cleanedTarget
      .replace(/\.md$/i, '')
      .replaceAll('\\', '/')
      .toLowerCase();

    const matched =
      pages.find((p) => p.id === raw || p.id === cleanedTarget) ??
      pages.find(
        (p) => p.title.toLowerCase() === lowerTarget || p.title.toLowerCase() === lowerRaw,
      ) ??
      pages.find((p) => {
        const normId = p.id.replace(/\.md$/i, '').replaceAll('\\', '/').toLowerCase();
        return normId === normalizedTarget || normId.endsWith(`/${normalizedTarget}`);
      }) ??
      resolvePageByWikilink(pages, cleanedTarget);

    const resolvedPageId = matched?.id ?? cleanedTarget;
    const existing = get().stackedPages.find((card) => card.id === resolvedPageId);

    set((state) => {
      const placeholder: StackedSidebarPage = existing
        ? { ...existing, collapsed: false, loading: true }
        : {
            id: resolvedPageId,
            title: matched?.title ?? cleanedTarget,
            content: '',
            tags: [],
            collapsed: false,
            loading: true,
          };
      const rest = state.stackedPages.filter((card) => card.id !== resolvedPageId);
      return {
        inspectorOpen: true,
        inspectorTab: 'stack' as InspectorTab,
        stackedPages: [placeholder, ...rest].slice(0, 8),
      };
    });

    try {
      const asked = askLock();
      const read = await client.call('page.read', { pageId: resolvedPageId });
      if (get().vaultPath !== expectedVaultPath) return;
      set((state) => {
        if (state.vaultPath !== expectedVaultPath) return state;
        const page = withoutLockedText(state, read, asked);
        const loadedCard: StackedSidebarPage = {
          id: page.id,
          title: page.title,
          content: page.content,
          tags: page.tags ?? [],
          collapsed: false,
          loading: false,
          ...(page.encrypted ? { encrypted: true } : {}),
        };
        return {
          inspectorOpen: true,
          inspectorTab: 'stack' as InspectorTab,
          stackedPages: [
            loadedCard,
            ...state.stackedPages.filter(
              (card) => card.id !== page.id && card.id !== resolvedPageId,
            ),
          ].slice(0, 8),
        };
      });
    } catch {
      if (get().vaultPath !== expectedVaultPath) return;
      set((state) => ({
        stackedPages: existing
          ? state.stackedPages.map((card) =>
              card.id === resolvedPageId ? { ...existing, collapsed: false, loading: false } : card,
            )
          : state.stackedPages.filter(
              (card) => !(card.id === resolvedPageId && card.loading),
            ),
      }));
    }
  },

  toggleStackCard: (pageId) =>
    set((state) => ({
      stackedPages: state.stackedPages.map((card) =>
        card.id === pageId ? { ...card, collapsed: !card.collapsed } : card,
      ),
    })),

  removeFromSidebarStack: (pageId) =>
    set((state) => ({
      stackedPages: state.stackedPages.filter((card) => card.id !== pageId),
    })),

  clearSidebarStack: () => set({ stackedPages: [] }),

  parseNaturalDate: async (phrase, locale) => {
    const { client, language } = get();
    if (!client || !phrase.trim()) return null;
    try {
      return await client.call('dates.parse', { phrase, locale: locale ?? language });
    } catch {
      return null;
    }
  },

  toggleVimMode: async (enabled) => {
    const next = enabled ?? !get().vimModeEnabled;
    set((state) => ({
      vimModeEnabled: next,
      vimMode: 'normal',
      vimStatusText: 'NORMAL',
      vimCommandBuffer: '',
      vimMessage: null,
      ...(state.settings ? { settings: { ...state.settings, vimMode: next } } : {}),
    }));
    const { client } = get();
    if (client) {
      await Promise.all([
        client.call('vim.reset', { mode: 'normal' }).catch(() => null),
        client.call('settings.set', { patch: { vimMode: next } }).catch(() => null),
      ]);
    }
  },

  feedVimKey: async (params, isAwaited) => {
    const { client } = get();
    if (!client) return null;
    try {
      const res = await client.call('vim.feed', params);
      if (isAwaited && !isAwaited()) return null;
      set({
        vimMode: res.mode,
        vimStatusText: res.statusText,
        vimCommandBuffer: res.commandBuffer,
        vimMessage: res.message ?? null,
      });
      return res;
    } catch {
      return null;
    }
  },

  resetVimMode: async (mode) => {
    const { client } = get();
    set({
      vimMode: mode ?? 'normal',
      vimStatusText: mode === 'insert' ? '-- INSERT --' : 'NORMAL',
      vimCommandBuffer: '',
      vimMessage: null,
    });
    if (client) {
      await client.call('vim.reset', mode ? { mode } : {}).catch(() => null);
    }
  },

  loadPageComments: async (pageId) => {
    const { client } = get();
    if (!client) return;
    try {
      const res = await client.call('comments.list', { pageId });
      set({ activePageComments: res });
    } catch {
      set({ activePageComments: null });
    }
  },

  addPageComment: async (params) => {
    const { client } = get();
    if (!client) return;
    const res = await client.call('comments.add', params);
    set({ activePageComments: res });
  },

  resolvePageComment: async (pageId, commentId, resolved) => {
    const { client } = get();
    if (!client) return;
    const res = await client.call('comments.resolve', { pageId, commentId, resolved });
    set({ activePageComments: res });
  },

  deletePageComment: async (pageId, commentId) => {
    const { client } = get();
    if (!client) return;
    const res = await client.call('comments.delete', { pageId, commentId });
    set({ activePageComments: res });
  },

  loadThemePages: async () => {
    const { client } = get();
    if (!client) return;
    try {
      const res = await client.call('themes.list', {});
      set({ themePages: res.pages, activeThemePath: res.activeThemePath ?? null });
    } catch {
      set({ themePages: [] });
    }
  },

  applyThemePage: async (themePath) => {
    const { client, dark, outlineStyle, reduceMotion, language } = get();
    if (!client) return;
    const res = await client.call('themes.apply', themePath ? { themePath } : {});
    applyThemeCssVars(res.cssVariables, { dark, outlineStyle, reduceMotion });
    set({
      themeCssVars: res.cssVariables,
      activeThemePath: res.activeThemePath ?? null,
    });
    get().pushToast({
      id: `theme-apply-${Date.now()}`,
      message: res.activeThemePath
        ? translatePlural(language, 'themePagesAppliedToast', res.appliedTokens)
        : translate(language, 'themePagesResetToast'),
      tone: 'success',
    });
  },

  setThemePagesModalOpen: (open) => {
    set((s) => ({
      themePagesModalOpen: open,
      paletteOpen: open ? false : s.paletteOpen,
      switcherOpen: open ? false : s.switcherOpen,
      shortcutsOpen: open ? false : s.shortcutsOpen,
      conflictModalOpen: open ? false : s.conflictModalOpen,
      vaultSwitcherOpen: open ? false : s.vaultSwitcherOpen,
      globalReplaceOpen: open ? false : s.globalReplaceOpen,
      notificationsOpen: open ? false : s.notificationsOpen,
      maintenanceModalOpen: open ? false : s.maintenanceModalOpen,
      templatePickerOpen: open ? false : s.templatePickerOpen,
      appLockModalOpen: open ? false : s.appLockModalOpen,
      drawingBoardOpen: open ? false : s.drawingBoardOpen,
    }));
    if (open) {
      void get().loadThemePages();
    }
  },

  loadDrawings: async () => {
    const { client } = get();
    if (!client) return;
    try {
      const res = await client.call('drawing.list', {});
      set({ drawingsList: res.drawings });
    } catch {
      set({ drawingsList: [] });
    }
  },

  readDrawing: async (path) => {
    const { client } = get();
    if (!client) return null;
    try {
      return await client.call('drawing.read', { path });
    } catch (err) {
      const error = normalizeRpcError(err);
      if (error.code === 'not_found') return null;
      throw error;
    }
  },

  saveDrawing: async (params) => {
    const { client, language } = get();
    if (!client) return null;
    const res = await client.call('drawing.save', params);
    // Saved, whatever comes of the lists: the board waits for the save alone.
    Promise.all([get().loadDrawings(), get().refreshCoreData()]).catch((err: unknown) => {
      const reason = normalizeRpcError(err).message;
      void diagLogEvent('app', 'warning', `the notebook was not read after a drawing was saved: ${reason}`);
    });
    get().pushToast({
      id: `drawing-save-${Date.now()}`,
      ...(res.insertError
        ? {
            message: translate(language, 'drawingNotInsertedToast', { error: res.insertError }),
            tone: 'warning',
          }
        : {
            message: translate(language, 'drawingSavedToast', { path: res.path }),
            tone: 'success',
          }),
    });
    return res;
  },

  importExcalidraw: async (sourcePath, targetName) => {
    const { client, language } = get();
    if (!client) return null;
    const res = await client.call('drawing.importExcalidraw', {
      sourcePath,
      ...(targetName ? { targetName } : {}),
    });
    await get().loadDrawings();
    get().pushToast({
      id: `drawing-import-${Date.now()}`,
      message: translate(language, 'drawingImportedToast', { path: res.path }),
      tone: 'success',
    });
    return res;
  },

  openDrawingBoard: (options) => {
    suspendedDrawingBoard = null;
    set((s) => {
      const path = options?.path ?? null;
      const pageId =
        options && 'insertIntoPageId' in options
          ? (options.insertIntoPageId ?? null)
          : path
            ? null
            : s.activePageId;
      const named = options?.draftId ? getDrawingDraft(options.draftId) : null;
      // An id without a draft is a board that was clean when it was hidden (the unlock).
      const cleanId = options?.draftId && !named ? options.draftId : null;
      // A draft comes back whole, with its own file and note, whether it is named or found by
      // what the board is opened for; one of another notebook is not opened.
      const draft =
        named?.vaultPath === s.vaultPath
          ? named
          : cleanId || options?.fresh
            ? null
            : findDrawingDraftFor(s.vaultPath, path, pageId);
      return {
        drawingBoardOpen: true,
        drawingDraftId: draft?.draftId ?? cleanId ?? allocateDrawingDraftId(),
        activeDrawingPath: draft ? draft.activeDrawingPath : path,
        drawingInsertTargetPageId: draft ? draft.insertTargetPageId : pageId,
        paletteOpen: false,
        switcherOpen: false,
        shortcutsOpen: false,
        componentGalleryOpen: false,
        conflictModalOpen: false,
        vaultSwitcherOpen: false,
        globalReplaceOpen: false,
        notificationsOpen: false,
        maintenanceModalOpen: false,
        templatePickerOpen: false,
        appLockModalOpen: false,
        themePagesModalOpen: false,
      };
    });
    void get().loadDrawings();
  },

  closeDrawingBoard: () => {
    suspendedDrawingBoard = null;
    set(CLOSED_DRAWING_BOARD);
  },

  openScanView: (options) =>
    set((s) => ({
      scanViewOpen: true,
      scanInsertTargetPageId: options?.insertIntoPageId ?? s.activePageId,
      paletteOpen: false,
      switcherOpen: false,
      shortcutsOpen: false,
      componentGalleryOpen: false,
    })),

  closeScanView: () =>
    set({
      scanViewOpen: false,
      scanInsertTargetPageId: null,
    }),

  setComponentGalleryOpen: (open) =>
    set((s) => ({
      componentGalleryOpen: open,
      paletteOpen: open ? false : s.paletteOpen,
    })),

  setIntroOpen: (open, rerun = false) =>
    set((s) => ({
      introOpen: open,
      introRerun: open ? rerun : false,
      startScreenOpen: open ? false : s.startScreenOpen,
      vaultSwitcherOpen: open ? false : s.vaultSwitcherOpen,
      paletteOpen: open ? false : s.paletteOpen,
      switcherOpen: open ? false : s.switcherOpen,
    })),

  setStartScreenOpen: (open, reason = 'switch') =>
    set((s) => ({
      startScreenOpen: open,
      startScreenReason: open ? reason : s.startScreenReason,
      introOpen: open ? false : s.introOpen,
      vaultSwitcherOpen: open ? false : s.vaultSwitcherOpen,
      paletteOpen: open ? false : s.paletteOpen,
      switcherOpen: open ? false : s.switcherOpen,
    })),

  setPendingNotebookStyle: (mode) => set({ pendingNotebookStyle: mode }),

  refreshRecentVaults: async () => {
    const { client } = get();
    if (!client) return;
    try {
      const status = await client.call('vault.status', {});
      set({ recentVaults: status.recentVaults });
    } catch {
      // non-fatal
    }
  },

  openOrCreateVault: async (rawPath, options) => {
    const trimmed = rawPath.trim();
    if (!trimmed) {
      throw new Error('Vault path is required');
    }
    const { client, pendingNotebookStyle } = get();
    if (!client) {
      throw new Error('Client is not ready');
    }
    let created = false;
    try {
      if (!(await get().openVault(trimmed))) return;
    } catch {
      const segments = trimmed.replace(/[\\/]+$/g, '').split(/[\\/]/).filter(Boolean);
      const fallbackName = segments[segments.length - 1] || 'Brulion';
      await get().createVault(options?.name?.trim() || fallbackName, trimmed);
      created = true;
    }
    if (options?.applyPendingStyle || created) {
      try {
        await client.call('vault.setConfig', {
          journalMode: pendingNotebookStyle,
          pageMode: pendingNotebookStyle,
        });
      } catch {
        // non-fatal if read-only or unavailable
      }
    }
    await get().refreshCoreData();
  },

  setLogsOpen: (open) =>
    set((s) => ({
      logsOpen: open,
      paletteOpen: open ? false : s.paletteOpen,
      switcherOpen: open ? false : s.switcherOpen,
    })),

  openQuickCapture: (initialText) =>
    set((s) => ({
      quickCaptureOpen: true,
      quickCaptureInitialText: typeof initialText === 'string' ? initialText : '',
      paletteOpen: false,
      switcherOpen: false,
      trayPreviewOpen: false,
      logsOpen: s.logsOpen,
    })),

  closeQuickCapture: () =>
    set({
      quickCaptureOpen: false,
      quickCaptureInitialText: '',
    }),

  setTrayPreviewOpen: (open) =>
    set((s) => ({
      trayPreviewOpen: open,
      paletteOpen: open ? false : s.paletteOpen,
      switcherOpen: open ? false : s.switcherOpen,
    })),

  loadDesktopSettings: async () => {
    try {
      const cfg = await desktopGetSettings();
      set({ desktopSettings: cfg });
      return cfg;
    } catch {
      return null;
    }
  },

  saveDesktopSettings: async (patch) => {
    try {
      const cfg = await desktopSaveSettings(patch);
      set({ desktopSettings: cfg });
      return cfg;
    } catch {
      return null;
    }
  },

  loadIpcStatus: async () => {
    try {
      const status = await ipcGetStatus();
      set({ ipcStatus: status });
      return status;
    } catch {
      return null;
    }
  },

  setIpcEnabled: async (enabled) => {
    try {
      const status = await ipcSetEnabled(enabled);
      set((s) => ({
        ipcStatus: status,
        desktopSettings: s.desktopSettings
          ? { ...s.desktopSettings, remoteControl: status.enabled }
          : s.desktopSettings,
      }));
      return status;
    } catch (err) {
      const msg = normalizeRpcError(err).message;
      set((s) => ({
        ipcStatus: s.ipcStatus ? { ...s.ipcStatus, error: msg } : null,
      }));
      return null;
    }
  },

  checkForUpdates: async (opts) => {
    set({ checkingUpdate: true });
    try {
      const status = await appCheckUpdate();
      set({
        updateStatus: status,
        updateDismissedSession: false,
        checkingUpdate: false,
      });
      return status;
    } catch (err) {
      const msg = normalizeRpcError(err).message;
      const prev = get().updateStatus;
      const failed: AppUpdateStatusDto = {
        currentVersion: prev?.currentVersion ?? get().desktopSettings?.appVersion ?? '0.54.0',
        latestVersion: prev?.latestVersion ?? '',
        updateAvailable: false,
        releaseUrl: prev?.releaseUrl ?? 'https://github.com/janusz-bit/brulion/releases',
        dismissedVersion: prev?.dismissedVersion ?? get().desktopSettings?.dismissedUpdateVersion ?? '',
        checkedAt: new Date().toISOString(),
        error: msg,
      };
      set({ updateStatus: failed, checkingUpdate: false });
      if (!opts?.silent) {
        get().pushToast({
          id: `update-check-err-${Date.now()}`,
          message: `${translate(get().language, 'settingsSystemUpdateError')}: ${msg}`,
          tone: 'danger',
        });
      }
      return failed;
    }
  },

  dismissUpdateLater: () => set({ updateDismissedSession: true }),

  skipUpdateVersion: async (version) => {
    const prevDismissed = get().desktopSettings?.dismissedUpdateVersion ?? '';
    const cfg = await appDismissUpdate(version).catch(() => null);
    set((s) => ({
      desktopSettings: cfg ?? (s.desktopSettings ? { ...s.desktopSettings, dismissedUpdateVersion: version } : null),
      updateStatus: s.updateStatus ? { ...s.updateStatus, dismissedVersion: version } : s.updateStatus,
    }));
    const lang = get().language;
    get().pushToast({
      id: `update-skip-${version}`,
      message: translate(lang, 'shellUpdateSkippedToast', { version: version.startsWith('v') ? version : `v${version}` }),
      tone: 'neutral',
      actionLabel: translate(lang, 'trayTaskUndo'),
      onAction: () => {
        void (async () => {
          const restored = await appDismissUpdate(prevDismissed).catch(() => null);
          set((st) => ({
            desktopSettings:
              restored ??
              (st.desktopSettings ? { ...st.desktopSettings, dismissedUpdateVersion: prevDismissed } : null),
            updateStatus: st.updateStatus
              ? { ...st.updateStatus, dismissedVersion: prevDismissed }
              : st.updateStatus,
            updateDismissedSession: false,
          }));
        })();
      },
    });
  },

  unskipUpdateVersion: async () => {
    const cfg = await appDismissUpdate('').catch(() => null);
    set((s) => ({
      desktopSettings: cfg ?? (s.desktopSettings ? { ...s.desktopSettings, dismissedUpdateVersion: '' } : null),
      updateStatus: s.updateStatus ? { ...s.updateStatus, dismissedVersion: '' } : s.updateStatus,
      updateDismissedSession: false,
    }));
  },

  startGlobalTimer: ({ id, kind, subject, durationSeconds, originDestination }) => {
    const timerId = id ?? `timer-${kind}-${Date.now()}`;
    const dur = Math.max(1, Math.round(durationSeconds));
    const item: GlobalTimerItem = {
      id: timerId,
      kind,
      subject,
      durationSeconds: dur,
      remainingSeconds: dur,
      endAtMs: Date.now() + dur * 1000,
      state: 'running',
      originDestination,
    };
    set((s) => ({
      activeTimers: [...s.activeTimers.filter((tm) => tm.id !== timerId), item],
      primaryTimerId: timerId,
    }));
    return timerId;
  },

  addTimerSeconds: (id, seconds) =>
    set((s) => ({
      activeTimers: s.activeTimers.map((tm) => {
        if (tm.id !== id || tm.source === 'extension') return tm;
        if (tm.state === 'running' && tm.endAtMs != null) {
          const rem = Math.max(0, (tm.endAtMs - Date.now()) / 1000) + seconds;
          return {
            ...tm,
            durationSeconds: tm.durationSeconds + seconds,
            remainingSeconds: rem,
            endAtMs: Date.now() + rem * 1000,
          };
        }
        return {
          ...tm,
          durationSeconds: tm.durationSeconds + seconds,
          remainingSeconds: tm.remainingSeconds + seconds,
          state: tm.state === 'done' ? 'paused' : tm.state,
        };
      }),
    })),

  toggleTimerPause: (id) =>
    set((s) => ({
      activeTimers: s.activeTimers.map((tm) => {
        if (tm.id !== id || tm.source === 'extension') return tm;
        if (tm.state === 'running') {
          const rem = tm.endAtMs != null ? Math.max(0, (tm.endAtMs - Date.now()) / 1000) : tm.remainingSeconds;
          return { ...tm, state: 'paused', remainingSeconds: rem, endAtMs: null };
        }
        if (tm.state === 'paused') {
          return {
            ...tm,
            state: 'running',
            endAtMs: Date.now() + Math.max(1, tm.remainingSeconds) * 1000,
          };
        }
        return tm;
      }),
    })),

  stopGlobalTimer: (id) => {
    const target = get().activeTimers.find((tm) => tm.id === id);
    set((s) => {
      const next = s.activeTimers.filter((tm) => tm.id !== id);
      return {
        activeTimers: next,
        primaryTimerId: s.primaryTimerId === id ? (next[0]?.id ?? null) : s.primaryTimerId,
      };
    });
    if (target?.source === 'extension' && isTauriRuntime()) {
      const ticket = extTimersGuard.begin();
      const expectedVault = get().vaultPath;
      void extVmStopTimer(id).then(
        (res) => {
          if (!ticket.isCurrent() || get().vaultPath !== expectedVault || get().lockStatus.locked) {
            return;
          }
          replaceExtensionTimers(get, set, res, { invalidateHydration: true });
        },
        (err: unknown) => {
          void diagLogEvent(
            'app',
            'warning',
            `cannot stop extension timer ${id}: ${err instanceof Error ? err.message : String(err)}`,
          );
          if (ticket.isCurrent() && get().vaultPath === expectedVault && !get().lockStatus.locked) {
            void get().hydrateExtensionTimers();
          }
        },
      );
    }
  },

  restartGlobalTimer: (id) =>
    set((s) => ({
      activeTimers: s.activeTimers.map((tm) =>
        tm.id === id && tm.source !== 'extension'
          ? {
              ...tm,
              remainingSeconds: tm.durationSeconds,
              endAtMs: Date.now() + tm.durationSeconds * 1000,
              state: 'running',
            }
          : tm,
      ),
    })),

  dismissGlobalTimer: (id) =>
    set((s) => {
      const next = s.activeTimers.filter((tm) => tm.id !== id);
      return {
        activeTimers: next,
        primaryTimerId: s.primaryTimerId === id ? (next[0]?.id ?? null) : s.primaryTimerId,
      };
    }),

  markGlobalTimerDone: (id) =>
    set((s) => ({
      activeTimers: s.activeTimers.map((tm) =>
        tm.id === id ? { ...tm, state: 'done', remainingSeconds: 0, endAtMs: null } : tm,
      ),
    })),

  selectPrimaryTimer: (id) => set({ primaryTimerId: id }),

  hydrateExtensionTimers: async () => {
    if (!isTauriRuntime()) return;
    const { ready, vaultPath, lockStatus } = get();
    if (!ready || !vaultPath || lockStatus.locked) {
      set((state) => clearExtensionTimersPatch(state));
      return;
    }
    const ticket = extTimersGuard.begin();
    try {
      const res = await extVmListTimers();
      if (!ticket.isCurrent() || get().vaultPath !== vaultPath || get().lockStatus.locked) {
        return;
      }
      replaceExtensionTimers(get, set, res, { invalidateHydration: false });
    } catch (err) {
      void diagLogEvent(
        'app',
        'warning',
        `cannot list extension timers: ${err instanceof Error ? err.message : String(err)}`,
      );
    }
  },

  applyExtensionTimersEvent: (event) => {
    replaceExtensionTimers(get, set, event, { invalidateHydration: true });
  },

  handleExtensionNotifyEvent: (event) => {
    const { ready, vaultPath, lockStatus, pushToast } = get();
    if (!ready || !vaultPath || lockStatus.locked) return;
    if (event.deliveredOs) return;
    const extTitle = event.extensionTitle?.trim() ?? '';
    const subTitle = event.title?.trim() ?? '';
    const heading = extTitle && subTitle ? `${extTitle} — ${subTitle}` : extTitle || subTitle;
    const body = event.text?.trim() ?? '';
    const message = heading && body ? `${heading}: ${body}` : body || heading;
    if (!message) return;
    const targetPage = event.pagePath?.trim() || event.page?.trim() || '';
    const actionLabel = event.page?.trim() || targetPage;
    pushToast({
      id: `${EXT_NOTIFY_TOAST_PREFIX}${event.id}`,
      message,
      tone: 'neutral',
      ...(targetPage
        ? {
            actionLabel,
            onAction: () => {
              const current = get();
              if (current.lockStatus.locked || current.vaultPath !== vaultPath) return;
              openExtensionPage(get, targetPage);
            },
          }
        : {}),
    });
  },

  loadSpellConfig: async () => {
    const { client } = get();
    if (!client) return null;
    try {
      const cfg = await client.call('spell.getConfig', {});
      set({
        spellEnabled: cfg.enabled,
        spellAvailable: cfg.available,
        spellDictionaries: cfg.dictionaries,
        spellLanguages: cfg.languages,
        spellDictionary: cfg.dictionaryWords,
      });
      return cfg;
    } catch {
      return null;
    }
  },

  setSpellConfig: async (patch) => {
    const { client } = get();
    if (!client) return null;
    const cfg = await client.call('spell.setConfig', patch);
    set((s) => ({
      spellEnabled: cfg.enabled,
      spellAvailable: cfg.available,
      spellDictionaries: cfg.dictionaries,
      spellLanguages: cfg.languages,
      spellDictionary: cfg.dictionaryWords,
      spellRevision: s.spellRevision + 1,
    }));
    return cfg;
  },

  checkSpelling: async (text, languages) => {
    const { client, spellEnabled } = get();
    if (!client || !spellEnabled || !text.trim()) return null;
    try {
      return await client.call('spell.check', { text, languages });
    } catch {
      return null;
    }
  },

  checkSpellingBatch: async (texts, languages) => {
    const { client, spellEnabled } = get();
    if (!client || !spellEnabled || texts.length === 0) return null;
    try {
      return await client.call('spell.checkBatch', { texts, languages });
    } catch {
      return null;
    }
  },

  suggestSpelling: async (word) => {
    const { client, spellEnabled } = get();
    if (!client) throw new Error('No backend to ask for spelling suggestions');
    if (!spellEnabled || !word.trim()) return [];
    const res = await client.call('spell.suggest', { word });
    return res.suggestions;
  },

  addSpellWord: async (word) => {
    const { client, language } = get();
    if (!client) return null;
    const cfg = await client.call('spell.addWord', { word });
    set((s) => ({
      spellDictionary: cfg.dictionaryWords,
      spellRevision: s.spellRevision + 1,
    }));
    get().pushToast({
      id: `spell-add-${Date.now()}`,
      message: translate(language, 'spellAddedToast', { word }),
      tone: 'success',
    });
    return cfg;
  },

  ignoreSpellWord: async (word) => {
    const { client } = get();
    if (!client) return null;
    const cfg = await client.call('spell.ignoreWord', { word });
    set((s) => ({
      spellRevision: s.spellRevision + 1,
    }));
    return cfg;
  },

  loadWritingPresets: async () => {
    const { client, writingPresets } = get();
    if (writingPresets.length > 0) return writingPresets;
    if (!client) return [];
    try {
      const res = await client.call('writing.presets', {});
      set({ writingPresets: res.presets });
      return res.presets;
    } catch {
      return [];
    }
  },

  runWritingAssistant: async (payload, options) => {
    // The desktop app and the browser edition both ask the configured provider with the prompt
    // Rust builds from the preset, its target language and the instruction
    // (`brulion_writing::compose_instruction`); where neither runs, `aiWritingRun` says so.
    return await aiWritingRun(payload, options);
  },

  openWritingDialog: (opts) => set({ writingDialog: { open: true, ...opts } }),
  closeWritingDialog: () => set({ writingDialog: null }),

  listBlockRefs: async (params) => {
    const { client } = get();
    if (!client) return [];
    try {
      const res = await client.call('editor.blockRefs', params ?? {});
      return res.items;
    } catch {
      return [];
    }
  },

  listPageHeadings: async (params) => {
    const { client } = get();
    if (!client) return [];
    try {
      const res = await client.call('editor.headings', params ?? {});
      return res.items;
    } catch {
      return [];
    }
  },

  evaluateInputRule: async (text, cursor, sourceMode = false) => {
    const { client } = get();
    if (!client) return null;
    try {
      return await client.call('editor.inputRule', { text, cursor, typed: 1, sourceMode });
    } catch {
      return null;
    }
  },

  pasteHtml: async (html, text) => {
    const { client } = get();
    if (!client) throw new Error('No connection to the app shell');
    return client.call('editor.pasteHtml', { html, text });
  },

  mutateTable: async (pageId, tableIndex, op) => {
    const { client } = get();
    if (!client) return null;
    const res = await client.call('table.mutate', { pageId, tableIndex, op });
    set((s) => ({
      activePage: s.activePage?.id === pageId ? res.page : s.activePage,
      activePageRichBlocks: s.activePage?.id === pageId ? res.richBlocks : s.activePageRichBlocks,
    }));
    void get().refreshCoreData();
    return res;
  },

  exportTableCsv: async (pageId, tableIndex, separator) => {
    const { client } = get();
    if (!client) return null;
    try {
      return await client.call('table.exportCsv', {
        pageId,
        tableIndex,
        ...(separator ? { separator } : {}),
      });
    } catch {
      return null;
    }
  },

  loadJournalDayContext: async (date) => {
    const { client, vaultPath: expectedVaultPath } = get();
    if (!client) return null;
    try {
      const ctx = await client.call('journal.dayContext', date ? { date } : {});
      if (get().vaultPath !== expectedVaultPath) return null;
      set({ journalDayContext: ctx });
      return ctx;
    } catch {
      return null;
    }
  },

  loadPagesMeta: async (query) => {
    const { client } = get();
    if (!client) return [];
    try {
      const res = await client.call('pages.listMeta', query ? { query } : {});
      set({ pagesMeta: res.pages });
      return res.pages;
    } catch {
      return [];
    }
  },

  runPagesBulkAction: async (params) => {
    const { client, vaultPath } = get();
    if (!client) return null;
    try {
      const res = await client.call('pages.bulkAction', params);
      if (res.deletedPageIds.length > 0) {
        leaveDeletedPages(get, set, vaultPath, res.deletedPageIds);
      }
      await Promise.all([get().refreshCoreData(), get().loadPagesMeta()]);
      return res;
    } catch {
      return null;
    }
  },

  renameTag: async (oldTag, newTag) => {
    const { client } = get();
    if (!client) return null;
    try {
      const res = await client.call('tags.rename', { oldTag, newTag });
      set({ tags: res.tags });
      await get().refreshCoreData();
      return res;
    } catch {
      return null;
    }
  },

  loadTagBlocks: async (tag, limit = 50, offset = 0) => {
    const { client } = get();
    if (!client) return { items: [], total: 0 };
    const res = await client.call('tags.blocks', { tag, limit, offset });
    return {
      items: res.items,
      total: typeof res.total === 'number' ? res.total : res.items.length,
    };
  },

  loadSavedSearches: async () => {
    const { client } = get();
    if (!client) return [];
    try {
      const res = await client.call('search.savedList', {});
      set({ savedSearches: res.items });
      return res.items;
    } catch {
      return [];
    }
  },

  saveSearch: async (params) => {
    const { client } = get();
    if (!client) return [];
    try {
      const res = await client.call('search.save', params);
      set({ savedSearches: res.items });
      return res.items;
    } catch {
      return [];
    }
  },

  deleteSavedSearch: async (id) => {
    const { client } = get();
    if (!client) return [];
    try {
      const res = await client.call('search.delete', { id });
      set({ savedSearches: res.items });
      return res.items;
    } catch {
      return [];
    }
  },

  pushToast: (toast) => {
    const now = Date.now();
    const key = toastDedupKey(toast);
    for (const [sig, ts] of recentToastSignatures) {
      if (now - ts >= TOAST_DEDUP_WINDOW_MS) {
        recentToastSignatures.delete(sig);
      }
    }

    const currentToasts = get().toasts;
    const hasVisibleMatch = currentToasts.some(
      (existing) => existing.id === toast.id || toastDedupKey(existing) === key,
    );
    const lastPushedAt = recentToastSignatures.get(key);
    if (!hasVisibleMatch && lastPushedAt !== undefined && now - lastPushedAt < TOAST_DEDUP_WINDOW_MS) {
      return;
    }

    recentToastSignatures.set(key, now);
    clearToastTimer(toast.id);

    set((s) => {
      const remaining: ToastItem[] = [];
      for (const existing of s.toasts) {
        if (existing.id === toast.id || toastDedupKey(existing) === key) {
          clearToastTimer(existing.id);
        } else {
          remaining.push(existing);
        }
      }
      // The oldest give way, but never one that waits to be closed (`durationMs: 0`): it holds
      // what the user has to see, or a text that is nowhere else.
      let overflow = remaining.length - (MAX_VISIBLE_TOASTS - 1);
      const kept = remaining.filter((existing) => {
        if (overflow <= 0 || existing.durationMs === 0) return true;
        overflow -= 1;
        clearToastTimer(existing.id);
        return false;
      });
      return {
        toasts: [...kept, toast],
        // (Whoever let go of what this window holds was not asked about this one.)
        ...(holdsNotSavedText(toast) ? { keptTextIsLetGo: false } : {}),
      };
    });

    const durationMs =
      toast.durationMs !== undefined
        ? toast.durationMs
        : toast.actionLabel
          ? ACTION_TOAST_DURATION_MS
          : DEFAULT_TOAST_DURATION_MS;

    if (durationMs > 0) {
      const timer = setTimeout(() => {
        toastTimers.delete(toast.id);
        set((s) => ({
          toasts: s.toasts.filter((t) => t.id !== toast.id),
        }));
      }, durationMs);
      toastTimers.set(toast.id, timer);
    }
  },

  dismissToast: (id) => {
    clearToastTimer(id);
    set((s) => {
      const target = s.toasts.find((t) => t.id === id);
      if (target) {
        recentToastSignatures.delete(toastDedupKey(target));
      }
      return {
        toasts: s.toasts.filter((t) => t.id !== id),
      };
    });
  },
}));

// An encrypted note's text can leave the store, and come back, in more ways than one: an answer that
// the note is locked may come before `encryption.locked` does, and another window may unlock it.
// What is written about it goes and comes with the text, before the parts that show it are drawn.
// (Whether it is dropped is said by the lock itself.)
useAppStore.subscribe((state, prev) => {
  const { getState: get, setState: set } = useAppStore;
  const { activePage: page, lastPageRename: renamed } = state;
  // The old name of a renamed page is free: a page shown under it is another one, and from there to
  // the renamed page is a way between two pages.
  if (renamed && [state.activePageId, state.splitPageId].includes(renamed.from)) {
    set({ lastPageRename: null });
  }
  // What was made of a locked note's text can be on its way too (the outline after an edit, a QR
  // code), and says itself nothing of the lock.
  if (page && isLockedEncryptedPage(page)) {
    const madeOfText = {
      ...(state.activePageOutline.length > 0 ? { activePageOutline: [] } : {}),
      ...(state.activePageRichBlocks ? { activePageRichBlocks: null } : {}),
      ...(state.pageQr?.pageId === page.id ? { pageQr: null } : {}),
    };
    if (Object.keys(madeOfText).length > 0) set(madeOfText);
  }
  const hide = (pageId?: string) => {
    const hidden = lockSecretDrafts('hide', state, pageId, prev);
    if (Object.keys(hidden).length > 0) set(hidden);
  };
  if (prev.lockStatus.keyringCount > 0 && state.lockStatus.keyringCount === 0) hide();
  if (
    state.activePage === prev.activePage &&
    state.splitPage === prev.splitPage &&
    state.activePageEncryption === prev.activePageEncryption
  ) {
    return;
  }
  const open = openSecretPages(state);
  const wasOpen = openSecretPages(prev);
  for (const pageId of wasOpen) {
    const isShown = state.activePage?.id === pageId || state.splitPage?.id === pageId;
    if (!open.has(pageId) && isShown) hide(pageId);
  }
  for (const pageId of open) {
    if (!wasOpen.has(pageId)) showSecretDrafts(get, set, pageId);
  }
});

let unreadAppLockToast = '';

// A notebook that opened without the PIN it may have says so once, whichever answer brings it
// first (the start's, or that of another notebook opened): it is state in the shell, as an event
// of the start would find nobody listening. The toast stays until it is closed, no longer true, or
// in the way: the App Lock window says the same, and on a phone the toast lies on its buttons.
useAppStore.subscribe((state, prev) => {
  const { fileProblem } = state.lockStatus;
  if (fileProblem && !prev.lockStatus.fileProblem) {
    unreadAppLockToast = `app-lock-unread-${Date.now()}`;
    state.pushToast({
      id: unreadAppLockToast,
      message: fileProblem,
      tone: 'warning',
      durationMs: 0,
    });
  } else if (unreadAppLockToast && (!fileProblem || state.appLockModalOpen)) {
    const told = unreadAppLockToast;
    unreadAppLockToast = '';
    state.dismissToast(told);
  }
});

useAppStore.subscribe(boardsFollowStore);
useAppStore.subscribe((now, before) => {
  if (!isCoreBehindCanvas || now.activeDestination === 'canvas') return;
  if (before.activeDestination !== 'canvas' || now.lockStatus.locked) return;
  isCoreBehindCanvas = false;
  void now.refreshCoreData();
});

/**
 * Installs the frozen opt-in `window.__BRULION_FLOW_HARNESS__` controller bound to `useAppStore`.
 * Never called on default/production browser boot.
 */
export function installStoreFlowHarness(config?: FlowHarnessBootConfig): FlowHarnessHandle {
  setFlowHarnessActive(true);
  setWasmPersistenceHarnessBypass(true);
  if (config?.motionSuppressed !== undefined) {
    setFlowMotionSuppressed(config.motionSuppressed);
  }

  return installFlowHarnessHandle({
    version: 1,
    isActive: () => isFlowHarnessActive(),
    resetForFlow: (snapshotJson, opts) => useAppStore.getState().resetForFlow(snapshotJson, opts),
    setFixedClock: (utcMs, timeZone = null) => setFlowFixedClock(utcMs, timeZone),
    getFixedClock: () => getFixedDateMirror(),
    setMotionSuppressed: (suppressed) => setFlowMotionSuppressed(suppressed),
    isMotionSuppressed: () => isFlowMotionSuppressed(),
    exportSnapshot: () => {
      assertFlowHarnessActive('exportSnapshot');
      const bridge = getGlobalWasmBridge();
      if (!bridge || typeof bridge.exportSnapshot !== 'function') {
        throw new Error('brulion-wasm bridge does not support exportSnapshot');
      }
      return bridge.exportSnapshot();
    },
    getStateSummary: () => {
      const s = useAppStore.getState();
      return {
        ready: s.ready,
        vaultPath: s.vaultPath,
        language: s.language,
        dark: s.dark,
        activeDestination: s.activeDestination,
        activePageId: s.activePageId,
        tabsCount: s.tabs.length,
        toastsCount: s.toasts.length,
        activeTimersCount: s.activeTimers.length,
        jsErrorsCount: getJsErrorSnapshot().count,
        qaCoverageDestinations: getQaCoverageSnapshot().destinations.length,
        flowResetEpoch: s.flowResetEpoch,
      };
    },
    configureScriptedAcp: (scenario) => configureScriptedAcpForFlowHarness(scenario),
    resetScriptedAcp: () => resetScriptedAcpForFlowHarness(),
    dispose: () => {
      teardownFlowHarnessRuntime();
    },
  });
}

/**
 * Post-runtime harness hook called from `main.tsx` ONLY when opt-in flow harness boot was
 * explicitly requested. Synchronizes any pre-boot fixed clock onto the initialized WASM bridge
 * before `App` runs its initial `bootstrap`, then registers `window.__BRULION_FLOW_HARNESS__`.
 */
export function finalizeFlowHarnessBoot(config: FlowHarnessBootConfig): FlowHarnessHandle {
  if (typeof config.fixedClockUtcMs === 'number') {
    setWasmFixedClock(config.fixedClockUtcMs, config.fixedClockTimeZone ?? null);
  }
  return installStoreFlowHarness(config);
}

