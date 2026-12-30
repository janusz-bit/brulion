import type { StoreApi } from 'zustand';
import type { ToastItem } from '@/components';
import { normalizePolishCountdown, translate } from '@/i18n';
import {
  type AccentName,
  type AgentThread,
  type AiConfigDto,
  type AndroidActivation,
  type AndroidReminderInput,
  androidReminderSettingsFrom,
  type AppSettingsSnapshot,
  type AppUpdateStatusDto,
  type AttachmentFilterKind,
  type AttachmentItem,
  type BacklinkItem,
  type BackupsListResult,
  type BrulionClient,
  buildAndroidRemindersFromCalendar,
  type CalDavCalendarSummaryDto,
  type CalDavConfigDto,
  caldavListEvents,
  type CalendarItem,
  type CalendarViewMode,
  type CanvasDocument,
  type CleanupScanResult,
  type CodeProjectSummary,
  type CommandEntry,
  type CommentListResult,
  type ConflictEntry,
  DEFAULT_AI_CONFIG,
  DEFAULT_CALDAV_CONFIG,
  DEFAULT_KEYCHAIN_STATUS,
  DEFAULT_WEBHOOK_LIST,
  type DesktopSettingsDto,
  type DestinationKind,
  diagLogEvent,
  type DrawingSummaryDto,
  type EncryptionStatusResult,
  type ExtensionAppOverlayDto,
  type ExtensionContributionDto,
  type ExtensionQuestionDto,
  type ExtensionSummary,
  type ExternalCalendarEventDto,
  type ExtSuspendedQuestionDto,
  fetchAndroidCaldavAlarms,
  type FlashcardDeckSummary,
  type FlashcardItem,
  type FlashcardsSettingsDto,
  type FlashcardsStatsResult,
  type GraphDataResult,
  type GymSummaryResult,
  type GymUnit,
  type HabitEntry,
  type HistoryEntryDto,
  type HistoryReadResult,
  type HotkeyBindingDto,
  type IoCapabilitiesDto,
  type IoExportPlanResult,
  type IoFormatsResult,
  type IpcLiveUiStatePayload,
  ipcReportUiState,
  type IpcStatusDto,
  isAndroidTauri,
  isTauriRuntime,
  type JournalDay,
  type JournalDayContextResult,
  type KeychainStatusDto,
  type LinkedDevice,
  type LockStatus,
  mergeAndroidReminders,
  type NavigateTarget,
  normalizeRpcError,
  type NotificationItem,
  type OutlineHeading,
  type OutlineStyle,
  type PageBacklinksResult,
  type PageDetail,
  type PageMetaEntry,
  type PageQrResult,
  type PageRichBlocksResult,
  type PageStatsDto,
  type PeriodicListResult,
  type PlatformKind,
  type RecentVault,
  type RpcResult,
  type SavedSearchDto,
  type SavedTaskQuery,
  scheduleAndroidReminders,
  type ScheduleRuleDto,
  type SearchResult,
  type ShellEvent,
  type SpellDictionaryStatusDto,
  subscribeQuitRequested,
  type SyncDeletionItemDto,
  type SyncHistoryRunDto,
  type SyncProgressDto,
  type SyncStatus,
  type TabItem,
  type TagEntry,
  type TaskCounts,
  type TaskFilter,
  type TaskPageOption,
  type TaskSection,
  type TasksListParams,
  type TasksListResult,
  type TemplateEntryDto,
  type ThemeMode,
  type ThemePageDto,
  type TodaySummary,
  type TrashItemDto,
  type TreeListResult,
  type TreePageRef,
  type UiDensity,
  type UiLanguage,
  type UiLayoutSnapshot,
  type UpcomingReminder,
  type UserMacroEntry,
  type VaultStatsDto,
  type WebhookListDto,
  type WritingPresetDto,
} from '@/rpc';
import { findVaultAttachment } from '@/shell/assetUrls';
import { canvasRefusal } from '@/shell/canvasErrors';
import { isDestinationEnabled, isExtensionRunnable } from '@/shell/destinations';
import {
  draftSavesOnTheirWay,
  flushActiveEdits,
  holdsNotSavedText,
  sendsOnTheirWay,
  settleWithin,
  unsavedTexts,
} from '@/shell/draftFlush';
import { boardNameOf } from '@/shell/draftNames';
import { NON_NOTE_FILE_RE, resolvePageByWikilink } from '@/shell/fuzzy';
import { slugifyHeading } from '@/shell/OfmBlocks';
import {
  draftsToAskAbout,
  forgetPageDrafts,
  keepDraftsAgain,
  letGoOfDrafts,
  renameDrawingDraftTarget,
  renamePageDrafts,
  type UnsavedDraft,
  unsavedDrafts,
} from '@/shell/sessionDrafts';
import { askAboutTexts, dropSources, leaveSources, type SourceEditor, useUnsavedSources } from '@/shell/sourceSaves';
import { UI_ZOOM_STORAGE_KEY } from '@/styles/theme';
import { createAnswerOrder, createLatestWins } from '@/utils/latestWins';
import type { SettingsSectionId } from '../appStore';
import type {
  ActiveAiStreamState,
  AiReportTarget,
  AppState,
  CommentsBlockFilter,
  ContributionContext,
  ExtensionQuestionNativeContext,
  FolderModalState,
  GlobalMediaTrack,
  GlobalTimerItem,
  InFlightEditorCommand,
  InspectorTab,
  MaintenanceTab,
  PendingCommentBlock,
  PendingDerivedRefresh,
  PendingOwnEditorEvent,
  StackedSidebarPage,
  StartScreenReason,
  StoreSetter,
  SuspendedDrawingBoard,
  WindowTie,
} from './types';

/** Bound Zustand store handle registered once by `appStore.ts` to keep slices acyclic. */
let boundStore: StoreApi<AppState> | null = null;

export function bindStore(store: StoreApi<AppState>): void {
  boundStore = store;
}

export function getBoundStore(): StoreApi<AppState> {
  if (!boundStore) {
    throw new Error('useAppStore has not been initialized yet');
  }
  return boundStore;
}

/** Log a non-fatal error with its reason to diagnostics without throwing. */
export function logSwallowedError(context: string, err: unknown): void {
  const reason = err instanceof Error ? err.message : String(err);
  void diagLogEvent('app', 'warning', `${context}: ${reason}`);
}

/** `.catch()` handler that records the error reason to diagnostics and resolves to `null`. */
export function orNull(context: string): (err: unknown) => null {
  return (err: unknown) => {
    logSwallowedError(context, err);
    return null;
  };
}

/** `.catch()` handler that records the error reason to diagnostics and resolves to `undefined`. */
export function orVoid(context: string): (err: unknown) => void {
  return (err: unknown) => {
    logSwallowedError(context, err);
  };
}

/**
 * Single shared mutable runtime state across all Zustand slices and race guards.
 * Keeping every sequence counter, in-flight promise, and timer map here prevents
 * split state across notebook switches, locks, and refreshes.
 */
export const rt = {
  activeAcpThreadStreamCleanup: null as (() => void) | null,
  /** The threads the built-in AI answers: a new one is only here until its answer is written. */
  answeredThreadIds: new Set<string>(),
  /** The threads this window is deleting: what is written to them goes with them. */
  deletedHere: new Set<string>(),
  toastTimers: new Map<string, ReturnType<typeof setTimeout>>(),
  recentToastSignatures: new Map<string, number>(),
  /**
   * The last `navigate` event of the shell: how many there were, and where the last one led.
   * `runCommand` reads it to tell whether the shell's event has already taken the view where the
   * command's answer says to go.
   */
  lastNavigateEvent: { count: 0, target: '' },
  pendingDerivedRefresh: null as PendingDerivedRefresh | null,
  docsVaultTransitionInFlight: false,
  canvasReading: Promise.resolve() as Promise<void>,
  inFlightEditorCommands: [] as InFlightEditorCommand[],
  pendingOwnEditorEvents: [] as PendingOwnEditorEvent[],
  coreRefreshInFlight: null as Promise<void> | null,
  coreRefreshQueued: false,
  coreRefreshQueuedPromise: null as Promise<void> | null,
  coreRefreshQueuedResolve: null as (() => void) | null,
  /**
   * The questions of extensions whose answers are on their way: a second press answers nothing. The
   * questions themselves, not their serials: the VM and the shell each count their own.
   */
  answeringQuestions: new WeakSet<ExtensionQuestionDto>(),
  /** What the VM was last asked to follow (`followLuauExtensions`), and whether any Luau ran then. */
  luauFollowed: { key: '', ran: false },
  disabledTabsReconcileInFlight: null as Promise<void> | null,
  /**
   * A board on the screen saves after every pause in the work on it, and the answer has all of the board
   * already: nothing is read again for that (`vault.changed` with the reason `canvas`). The tree, the
   * tags and the rest do not know of the last saves then: they are read once the board is left.
   */
  isCoreBehindCanvas: false,
  /** The number of the last `cleanup.scan` asked for. */
  cleanupScanNumber: 0,
  /**
   * The drafts the user said may go with a quit, as they were then (not for a window's own close).
   * A draft that changed since is a new object and is asked about again.
   */
  quitLetGoDrafts: new WeakSet<object>(),
  /** When the shell last heard that the user is here: its idle lock counts from then. */
  lastLockActivityAt: 0,
  /** The app was left, until the shell has heard of it: that waits for the saves (`lock.activity`). */
  leavingTold: Promise.resolve() as Promise<void>,
  /** Settles once the last `encryption.locked` is on the screen: saved, then taken out. */
  notesLockShown: Promise.resolve() as Promise<void>,
  /**
   * When the user last typed or moved in a window that shows an encrypted text, on both clocks: the
   * wall clock can be set back, the other may stand still while the computer sleeps.
   */
  encryptedTextUsedAt: null as { wall: number; mono: number } | null,
  /** The latest search for a fragment that is not drawn yet; a newer one or leaving the page ends it. */
  fragmentScroll: 0,
  /** The board a lock hid, opened again on its draft by the unlock. */
  suspendedDrawingBoard: null as SuspendedDrawingBoard | null,
  /**
   * The order of the questions about the lock: how many were asked; up to which one an answer that
   * the app is open (`status`), or that keys are (`keys`), is too old to count; and up to which one
   * an answer "locked" (`unlocked`) or "no keys" (`opened`) is, as the user opened them since.
   */
  lockOrder: { asked: 0, status: 0, keys: 0, unlocked: 0, opened: 0 },
  /** Up to which question the answers are from before a lock: of every encrypted note, and of one. */
  textLocks: { every: 0, notes: new Map<string, number>() },
  /** Counts the ticks answered: a summary asked for before one may not have it. */
  habitTicks: 0,
  /**
   * The notebook that was opened while the app was locked, as one with a PIN is: the shell refused its
   * lists, which the core data does not have (templates, attachments, flashcards, extensions …). They
   * are read after the unlock.
   */
  listsBehindLock: null as string | null,
  /** That notebook is to show its journal, which a locked shell does not open. */
  isJournalBehindLock: false,
  /** The lists of an open notebook that a lock kept from the store: they are read after the unlock. */
  refusedByLock: new Set<'loadUserMacros' | 'loadExtensionContributions'>(),
  flowResetInFlight: false,
  flowResetSuppressingEvents: false,
  unreadAppLockToast: '',
};

/** `record` without `key` (the same object when it has none). */
export function omitKey<T>(record: Record<string, T>, key: string): Record<string, T> {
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

export const DEFAULT_TOAST_DURATION_MS = 4500;

export const ACTION_TOAST_DURATION_MS = 7000;

export const TOAST_DEDUP_WINDOW_MS = 1500;

export const MAX_VISIBLE_TOASTS = 3;

export function toastDedupKey(toast: Pick<ToastItem, 'message' | 'tone' | 'actionLabel'>): string {
  return `${toast.tone ?? 'neutral'}\u0000${toast.actionLabel ?? ''}\u0000${toast.message}`;
}

export function clearToastTimer(id: string): void {
  const existing = rt.toastTimers.get(id);
  if (existing !== undefined) {
    clearTimeout(existing);
    rt.toastTimers.delete(id);
  }
}

export function clearAllToastTimers(): void {
  for (const timer of rt.toastTimers.values()) {
    clearTimeout(timer);
  }
  rt.toastTimers.clear();
}

export const DEFAULT_TASK_COUNTS: TaskCounts = {
  all: 0,
  open: 0,
  overdue: 0,
  today: 0,
  reminder: 0,
  done: 0,
};

export const DEFAULT_SYNC_STATUS: SyncStatus = {
  state: 'local',
  lastSyncedAt: '—',
  conflictCount: 0,
  provider: 'Local',
};

export const DEFAULT_LOCK_STATUS: LockStatus = {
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

export function pad2(n: number): string {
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

export function currentIsoDate(now: Date = new Date()): string {
  return `${now.getFullYear()}-${pad2(now.getMonth() + 1)}-${pad2(now.getDate())}`;
}

export function addIsoDays(isoDate: string, days: number): string {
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

export function monthRangeForIsoDate(isoDate: string): { start: string; end: string } | null {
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

export function stripPageTargetFragment(raw: string): string {
  const withoutAlias = raw.split('|')[0] ?? raw;
  return ((withoutAlias.split('#')[0] ?? '').split('^')[0] ?? '').trim();
}

export const DRAWING_FILE_RE = /\.(?:svg|excalidraw|excalidraw\.md)$/i;

export function normalizeExactAttachmentPath(raw: string): string {
  return raw.trim().replace(/\\/g, '/').replace(/^\.\//, '').replace(/^\/+/, '');
}

export function findExactAttachmentPath(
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
export function drawingErrorOpensBoard(code: string | undefined): boolean {
  return code === 'drawing_damaged' || code === 'io_error';
}

/**
 * The drawing of Obsidian's Excalidraw plugin that a link means: such a file is a page
 * (`Plan.excalidraw.md`), and Obsidian writes the link without the `.md` (docs/SYNTAX.md, "Embeds of
 * drawings").
 */
export function drawingPageOf(target: string, state: AppState): string | undefined {
  const pages = (state.tree?.folders ?? [])
    .flatMap((folder) => folder.pages)
    .filter((page) => /\.excalidraw\.md$/i.test(page.id));
  const id = /\.md$/i.test(target) ? target : `${target}.md`;
  return (pages.find((page) => page.id === id) ?? resolvePageByWikilink(pages, target))?.id;
}

export function resolveSpecialFileRoute(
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

export function currentTargetFromState(state: AppState): NavigateTarget {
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
export function targetIsEnabled(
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
export function showsTarget(state: AppState, target: NavigateTarget): boolean {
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

export const navGuard = createLatestWins();

/** A split-pane open asked for later (or a close/swap/vault switch) supersedes earlier reads. */
export const splitPaneGuard = createLatestWins();

/** A drawing asked for later replaces one whose `drawing.read` has not answered yet. */
export const drawingOpenGuard = createLatestWins();

export const calendarLoadGuard = createLatestWins();

export const derivedRefreshGuard = createLatestWins();

export const DERIVED_REFRESH_DEBOUNCE_MS = 180;

export function cancelPendingDerivedRefresh(invalidateGuard = true): void {
  if (rt.pendingDerivedRefresh) {
    clearTimeout(rt.pendingDerivedRefresh.timer);
    rt.pendingDerivedRefresh = null;
  }
  if (invalidateGuard) {
    derivedRefreshGuard.invalidate();
  }
}

export function areTreePageRefsEqual(a: readonly TreePageRef[], b: readonly TreePageRef[]): boolean {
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

export function areTreeListsEqual(a: TreeListResult | null, b: TreeListResult | null): boolean {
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

export function areTagListsEqual(a: readonly TagEntry[], b: readonly TagEntry[]): boolean {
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

export async function executeDerivedRefresh(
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
    client.call('tree.list', {}).catch(orNull('tree.list')),
    client.call('tasks.list', effectiveTaskParams).catch(orNull('tasks.list')),
    client.call('tags.list', {}).catch(orNull('tags.list')),
    shouldFetchGraph ? client.call('graph.data', {}).catch(orNull('graph.data')) : Promise.resolve(null),
    includePageScoped && activeDestination === 'journal'
      ? client
          .call('journal.dayContext', todayIso ? { date: todayIso } : {})
          .catch(orNull('journal.dayContext'))
      : Promise.resolve(null),
    fetchPageExtras
      ? Promise.all([
          client.call('page.backlinks', { pageId: targetPageId }).catch(orNull('page.backlinks')),
          client.call('page.outline', { pageId: targetPageId }).catch(orNull('page.outline')),
          client.call('page.richBlocks', { pageId: targetPageId }).catch(orNull('page.richBlocks')),
          client.call('stats.summary', { pageId: targetPageId }).catch(orNull('stats.summary')),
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

export function scheduleDerivedRefresh(
  client: BrulionClient,
  expectedVaultPath: string,
  pageId: string,
  get: () => AppState,
  set: StoreSetter,
): void {
  const startEncryptionLockRevision = get().encryptionLockRevision;
  cancelPendingDerivedRefresh(true);
  const timer = setTimeout(() => {
    if (rt.pendingDerivedRefresh?.timer === timer) {
      rt.pendingDerivedRefresh = null;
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
  rt.pendingDerivedRefresh = {
    timer,
    client,
    vaultPath: expectedVaultPath,
    pageId,
    encryptionLockRevision: startEncryptionLockRevision,
  };
}

export const androidReminderSyncGuard = createLatestWins();

export const canvasLoadGuard = createLatestWins();

/** Begun with each save of a board and each answer: a board read meanwhile may be the old one. */
export const canvasSaveGuard = createLatestWins();

export const canvasFollowGuard = createLatestWins();

/** Settles when the board that is being opened (`loadCanvas`), if any, is in the store or refused. */
export const canvasIsRead = (): Promise<void> => rt.canvasReading;

/** The board as its file has it, never as it was before a save that is over by now. */
export async function readCanvas(client: BrulionClient, canvasId: string): Promise<CanvasDocument> {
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
export const calendarPickGuard = createLatestWins();

/**
 * Which task list request is the latest one. `loadTasks` and the lists taken again after a task
 * changes begin a new ticket; an answer (or a failure) that finds a newer request in charge is
 * dropped, so the filter, its params and the sections shown always come from the same, latest
 * request.
 */
export const tasksLoadGuard = createLatestWins();

/**
 * Which `runSearch` is the latest one, a cleared query included: an older query answering later
 * (or failing) changes nothing.
 */
export const searchGuard = createLatestWins();

export const attachmentsLoadGuard = createLatestWins();

/**
 * The order of the lists of the agents' threads. A turn has the list read several times (a message
 * recorded, the turn's start and end), and a change of the notebook reads it with everything else:
 * the answer of a reading begun before an answer was recorded must not take it off the screen again.
 */
export const agentsListOrder = createAnswerOrder();

/** The parts of the state a `tasks.list` answer fills. */
export function taskListState(res: TasksListResult, fallbackQueryText: string) {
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
export async function relistTasks(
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
export async function relistExternalEvents(get: () => AppState, set: StoreSetter): Promise<void> {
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
export const bootstrapGuard = createLatestWins();

export const aiConfigLoadGuard = createLatestWins();

export const editorMutationGuard = createLatestWins();

export const OWN_EDITOR_EVENT_TTL_MS = 2000;

export const coreRefreshGuard = createLatestWins();

/**
 * The macro list's order of answers: `loadUserMacros`, `saveUserMacro` and `deleteUserMacro` each
 * take a ticket, and only the newest one sets the list. A change of notebook and `dispose`
 * invalidate every ticket, so an answer for the notebook that was left never lands in the next.
 */
export const macrosGuard = createLatestWins();

/**
 * The list of sync conflicts' order of answers, kept as the macros' one: only the newest reading
 * sets the list, and none for a notebook that was left.
 */
export const conflictsGuard = createLatestWins();

/**
 * The same for the extensions with their overlay, and for the items they add to the interface:
 * two lists, each with the newest request's answer, and none of a notebook that was left.
 */
export const extensionsGuard = createLatestWins();

export const contributionsGuard = createLatestWins();

/** After this long without an end, a command or an answered question says that it goes on. */
export const EXTENSION_WORKING_MS = 900;

export const extTimersGuard = createLatestWins();

export const EXT_NOTIFY_TOAST_PREFIX = 'ext-notify-';

export const disabledTabsReconcileGuard = createLatestWins();

export function resetCoreRefreshCoordination(): void {
  coreRefreshGuard.invalidate();
  rt.coreRefreshInFlight = null;
  rt.coreRefreshQueued = false;
  const pendingResolve = rt.coreRefreshQueuedResolve;
  rt.coreRefreshQueuedPromise = null;
  rt.coreRefreshQueuedResolve = null;
  pendingResolve?.();
  disabledTabsReconcileGuard.invalidate();
  rt.disabledTabsReconcileInFlight = null;
  rt.inFlightEditorCommands = [];
  rt.pendingOwnEditorEvents = [];
  rt.isCoreBehindCanvas = false;
  editorMutationGuard.invalidate();
  cancelPendingDerivedRefresh(true);
  androidReminderSyncGuard.invalidate();
}

export function consumeOwnEditorVaultEvent(vaultPath: string, reason: string): boolean {
  if (reason !== 'pages' && reason !== 'journal') {
    return false;
  }
  const unabsorbedFlight = rt.inFlightEditorCommands.find(
    (entry) => !entry.absorbed && (!entry.vaultPath || entry.vaultPath === vaultPath),
  );
  if (unabsorbedFlight) {
    unabsorbedFlight.absorbed = true;
    return true;
  }
  const now = Date.now();
  rt.pendingOwnEditorEvents = rt.pendingOwnEditorEvents.filter((entry) => entry.expiresAt > now);
  const pendingIdx = rt.pendingOwnEditorEvents.findIndex(
    (entry) => !entry.vaultPath || entry.vaultPath === vaultPath,
  );
  if (pendingIdx >= 0) {
    rt.pendingOwnEditorEvents.splice(pendingIdx, 1);
    return true;
  }
  return false;
}

/** A start that finds another notebook open than this window had: its board is no board of that one. */
export function boardOfNotebook(
  vaultPath: string,
): Partial<Pick<AppState, 'activeCanvas' | 'canvasRequestedId'>> {
  if (getBoundStore().getState().vaultPath === vaultPath) return {};
  canvasLoadGuard.invalidate();
  return { activeCanvas: null, canvasRequestedId: null };
}

/** The board on the screen is read again, as the rest of the notebook. */
export function followBoard(get: () => AppState): void {
  if (get().activeDestination === 'canvas') void get().followCanvas();
}

/** The editors a navigation of the main view takes off the screen; the split pane stays. */
export function isInMainView({ place }: SourceEditor): boolean {
  return place !== 'split';
}

/**
 * A page renamed or moved: the drafts kept for it go with it. What it answers is set in one update
 * with the page's new id, so that the views that show it see both at once.
 */
export function pageGotAnotherId(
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
export function leaveDeletedPages(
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
export function isDay(pageId: string): (editor: SourceEditor) => boolean {
  return ({ place, note }) => place === 'day' && note().id === pageId;
}

export function isInSplitPane({ place }: SourceEditor): boolean {
  return place === 'split';
}

export function navigationLeaves(editor: SourceEditor, target: NavigateTarget): boolean {
  if (!isInMainView(editor)) return false;
  return editor.place === 'day'
    ? target.destination !== 'journal'
    : target.destination !== 'page' ||
        stripPageTargetFragment(target.pageId ?? '') !== editor.note().id;
}

/** What is typed goes to the shell before the window does. (One whose notebook is not open keeps it.) */
export async function flushBeforeLeaving(ms: number): Promise<void> {
  const { notebookIsAway } = getBoundStore().getState();
  const saves = notebookIsAway ? draftSavesOnTheirWay() : flushActiveEdits();
  await settleWithin([...saves, ...sendsOnTheirWay()], ms);
}

export const flushActiveEditorBeforeQuit = (): Promise<void> => flushBeforeLeaving(500);

export function quitDraftsToAskAbout(): UnsavedDraft[] {
  return draftsToAskAbout().filter(
    ({ work }) => !work.every((draft) => rt.quitLetGoDrafts.has(draft)),
  );
}

export function letGoOfDraftsForQuit(): void {
  for (const { work } of unsavedDrafts()) work.forEach((draft) => rt.quitLetGoDrafts.add(draft));
}

export function keepQuitDraftsAgain(): void {
  rt.quitLetGoDrafts = new WeakSet();
}

/**
 * The app or a window closes, and what was typed was just tried: whether the user is not to be asked
 * first about what is lost with it: a text that could not be saved, and the drafts of every notebook
 * (`draftsToAskAbout`, plus `quitLetGoDrafts` during a quit). (Behind the lock the lock screen asks,
 * naming no note.)
 */
export function mayLeaveWindow({
  staysWhenSaved = false,
  isQuit = false,
} = {}): true | Promise<boolean> {
  const answer = getBoundStore().getState().notebookIsAway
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
export function mayLeaveAway(staysWhenSaved: boolean, isQuit: boolean): true | Promise<boolean> {
  const { keptTextIsLetGo, toasts, activePage, language } = getBoundStore().getState();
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
export function mayQuit(): true | Promise<boolean> {
  const answer = mayLeaveWindow({ staysWhenSaved: true, isQuit: true });
  if (answer === true || !getBoundStore().getState().notebookIsAway) return answer;
  return answer.then((leave) => {
    // The shell asks every window once more before it quits: this one says nothing again then.
    getBoundStore().setState({ keptTextIsLetGo: leave });
    return leave;
  });
}

/**
 * The quit is off: a window was told to stay. What was let go of for it is there as before, and the
 * next quit asks about it anew; a question still open for it (`isAsking`) goes unanswered.
 */
export function quitIsOff(isAsking: boolean): void {
  getBoundStore().setState({ keptTextIsLetGo: false });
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

export function subscribeLiveUiStateReporting(): () => void {
  if (!isTauriRuntime()) return () => {};
  let lastKey = '';
  const push = () => {
    const payload = buildLiveUiStatePayload(getBoundStore().getState());
    const key = JSON.stringify(payload);
    if (key === lastKey) return;
    lastKey = key;
    void ipcReportUiState(payload);
  };
  push();
  const unsubStore = getBoundStore().subscribe(() => {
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

export const subscribeQuit = () =>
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

export function nextWidgetRevisionPatch(state: {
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
export async function syncAndroidRemindersBestEffort(
  platform: PlatformKind,
  items: CalendarItem[],
  settings?: AppSettingsSnapshot | null,
  isDocsVault?: () => boolean,
  calendarAlarms: AndroidReminderInput[] = [],
): Promise<void> {
  if (!isAndroidTauri(platform) || isDocsVault?.() || rt.docsVaultTransitionInFlight) {
    return;
  }
  try {
    const nativeSettings = settings ? androidReminderSettingsFrom(settings) : undefined;
    if (settings && !settings.remindersEnabled) {
      await scheduleAndroidReminders([], nativeSettings).catch(orVoid('scheduleAndroidReminders'));
      return;
    }
    const reminders = mergeAndroidReminders(
      buildAndroidRemindersFromCalendar(items, Date.now(), settings?.alarmRingMinutes),
      calendarAlarms,
    );
    await scheduleAndroidReminders(reminders, nativeSettings).catch(orVoid('scheduleAndroidReminders'));
  } catch (err) {
  logSwallowedError('syncAndroidRemindersBestEffort: Best-effort native reminder sync; never crash UI flows', err);
}
}

/** The path of a calendar event's notification: `calendar:` + the event's day (ISO). */
export const ANDROID_CALENDAR_ACTIVATION_PREFIX = 'calendar:';

/**
 * Opens what a tapped Android notification points at: the reminder's note at its line, or — for an
 * alarm of a CalDAV event, whose path is `calendar:<day>` — the calendar on that day.
 */
export function openAndroidActivation(activation: AndroidActivation, get: () => AppState): void {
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
      .catch(orVoid('openAndroidActivation.navigate'));
    return;
  }
  const line =
    typeof activation.line === 'number' && Number.isFinite(activation.line) && activation.line >= 0
      ? activation.line
      : undefined;
  void get()
    .openPage(activation.path, line !== undefined ? { line } : undefined)
    .catch(orVoid('openAndroidActivation.openPage'));
}

/**
 * After an event of a CalDAV calendar was added, changed or deleted on this device: the phone's
 * schedule is built again, since the event's alarm (`VALARM`) is part of it. Best effort, not
 * waited for.
 */
export function resyncAndroidCalendarAlarms(get: () => AppState): void {
  const { client, platform, settings } = get();
  void syncAndroidRemindersFromBackend(client, platform, settings, () => get().isDocsVault);
}

export async function syncAndroidRemindersFromBackend(
  client: BrulionClient | null,
  platform: PlatformKind,
  settings?: AppSettingsSnapshot | null,
  isDocsVault?: () => boolean,
): Promise<void> {
  if (!isAndroidTauri(platform) || !client || isDocsVault?.() || rt.docsVaultTransitionInFlight) {
    return;
  }
  const syncTicket = androidReminderSyncGuard.begin();
  if (settings && !settings.remindersEnabled) {
    if (isDocsVault?.() || rt.docsVaultTransitionInFlight) {
      return;
    }
    await scheduleAndroidReminders([], androidReminderSettingsFrom(settings)).catch(orVoid('scheduleAndroidReminders'));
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
    if (!syncTicket.isCurrent() || isDocsVault?.() || rt.docsVaultTransitionInFlight) {
      return;
    }
    await syncAndroidRemindersBestEffort(
      platform,
      res.items,
      settings,
      isDocsVault,
      calendarAlarms,
    );
  } catch (err) {
  logSwallowedError('syncAndroidRemindersFromBackend: Best-effort native reminder sync; never crash UI flows', err);
}
}

export function combineCleanups(cleanups: Array<() => void>): (() => void) | null {
  if (cleanups.length === 0) {
    return null;
  }
  return () => {
    for (const fn of cleanups) {
      try {
        fn();
      } catch (err) {
  logSwallowedError('combineCleanups: Ignore teardown errors during cleanup', err);
}
    }
  };
}

export const BORDERLESS_SHEET_STORAGE_KEY = 'brulion.borderlessSheet';

export const RESTRICTED_MODE_STORAGE_KEY = 'brulion.restrictedMode';

export function readPersistedRestrictedMode(): boolean {
  try {
    if (typeof window !== 'undefined' && typeof window.localStorage !== 'undefined') {
      const stored = window.localStorage.getItem(RESTRICTED_MODE_STORAGE_KEY);
      if (stored === 'false') return false;
      if (stored === 'true') return true;
    }
  } catch (err) {
  logSwallowedError('readPersistedRestrictedMode: Ignore restricted storage access and default to safe restricted mode', err);
}
  return true;
}

export function normalizeUpcomingReminderCountdown(
  reminder: UpcomingReminder | null,
): UpcomingReminder | null {
  if (!reminder) return null;
  const fixed = normalizePolishCountdown(reminder.countdown);
  return fixed === reminder.countdown ? reminder : { ...reminder, countdown: fixed };
}

export function scrollToDomFragment(fragment: string): boolean {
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

export function cancelScrollToFragment(): void {
  rt.fragmentScroll += 1;
}

export function scheduleScrollToFragment(fragment: string): void {
  if (!fragment.trim() || typeof window === 'undefined') return;
  cancelScrollToFragment();
  const scroll = rt.fragmentScroll;
  let attempts = 0;
  const tryScroll = () => {
    if (scroll !== rt.fragmentScroll || scrollToDomFragment(fragment)) return;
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

export function readPersistedBorderlessSheet(): boolean {
  try {
    if (typeof window !== 'undefined' && typeof window.localStorage !== 'undefined') {
      const stored = window.localStorage.getItem(BORDERLESS_SHEET_STORAGE_KEY);
      if (stored === 'false') return false;
      if (stored === 'true') return true;
    }
  } catch (err) {
  logSwallowedError('readPersistedBorderlessSheet: Ignore restricted storage access and keep clean borderless default', err);
}
  return true;
}

export function syncBorderlessSheetAttribute(enabled: boolean): void {
  if (typeof document !== 'undefined') {
    document.documentElement.dataset.borderlessSheet = enabled ? 'true' : 'false';
  }
}

export const INITIAL_BORDERLESS_SHEET = readPersistedBorderlessSheet();

syncBorderlessSheetAttribute(INITIAL_BORDERLESS_SHEET);

/** What is shown beside a page, without anything of its text. */
export const NOTHING_OF_A_PAGE = {
  activePageOutline: [],
  activePageRichBlocks: null,
  activePageBacklinks: { linked: [], unlinked: [], outgoing: [], outgoingUnlinked: [] },
  activePageStats: null,
  activePageComments: null,
};

export const CLOSED_DRAWING_BOARD = {
  drawingBoardOpen: false,
  drawingDraftId: null as string | null,
  activeDrawingPath: null as string | null,
  drawingInsertTargetPageId: null as string | null,
};

export function sayCanvasNotOpened(get: () => AppState, canvasId: string, err: unknown): void {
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
export const HEARD_WHILE_AWAY: ReadonlySet<ShellEvent['type']> = new Set(['lock.changed', 'theme.changed']);

/** The state after a `habits.summary`. */
export function habitsPatch(
  res: RpcResult<'habits.summary'>,
): Pick<AppState, 'habits' | 'habitsToday' | 'habitsFileProblem'> {
  return {
    habits: res.habits,
    habitsToday: res.today,
    habitsFileProblem: res.fileProblem ?? null,
  };
}

export const FLOW_TRANSIENT_STORAGE_KEYS = [
  BORDERLESS_SHEET_STORAGE_KEY,
  RESTRICTED_MODE_STORAGE_KEY,
  UI_ZOOM_STORAGE_KEY,
  'brulion.fontUi',
  'brulion.fontReading',
  'brulion.fontMono',
] as const;

export function clearFlowTransientLocalStorage(): void {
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

export const INITIAL_DATA_STATE = {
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
