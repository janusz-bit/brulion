import {
  type AgentThread,
  type AttachmentFilterKind,
  type AttachmentItem,
  type BacklinkItem,
  type BackupsListResult,
  type BrulionClient,
  type CalendarItem,
  type CalendarViewMode,
  type CleanupScanResult,
  type CommentListResult,
  type ConflictEntry,
  diagLogEvent,
  type DrawingSummaryDto,
  type EncryptionStatusResult,
  type ExtensionAppOverlayDto,
  type ExtensionContributionDto,
  type ExtensionSummary,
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
  type IoExportPlanResult,
  type JournalDay,
  type JournalDayContextResult,
  type NavigateTarget,
  normalizeRpcError,
  type NotificationItem,
  type OutlineHeading,
  type PageBacklinksResult,
  type PageDetail,
  type PageMetaEntry,
  type PageQrResult,
  type PageRichBlocksResult,
  type PageStatsDto,
  type PeriodicListResult,
  type SavedSearchDto,
  type SavedTaskQuery,
  type SearchResult,
  type ShellEvent,
  type SyncDeletionItemDto,
  type SyncHistoryRunDto,
  type SyncProgressDto,
  type TabItem,
  type TagEntry,
  type TaskFilter,
  type TaskPageOption,
  type TaskSection,
  type TasksListParams,
  type TemplateEntryDto,
  type ThemePageDto,
  type TodaySummary,
  type TrashItemDto,
  type TreeListResult,
  type UpcomingReminder,
  type UserMacroEntry,
  type VaultStatsDto,
} from '@/rpc';
import { retryRefusedBoards } from '@/shell/canvasSaves';
import { flushActiveEdits, saveOpenFields, settleWithin } from '@/shell/draftFlush';
import { clearExtMacroCache } from '@/shell/extMacroCache';
import { localTodayIso } from '@/shell/localDay';
import {
  forgetNotebookSessionDrafts,
  forgetSecretSessionDrafts,
  keepDraftsAgain,
  type UnsavedDraft,
  unsavedDrafts,
  writtenPaneChat,
} from '@/shell/sessionDrafts';
import { leaveSources, useUnsavedSources } from '@/shell/sourceSaves';
import type { LatestTicket } from '@/utils/latestWins';
import { freeTextOfGoneThreads } from './agentsHelpers';
import {
  clearExtensionNotifyToasts,
  clearExtensionTimersPatch,
  reconcileDisabledExtensionState,
} from './extensionsHelpers';
import {
  answeredLock,
  askLock,
  lockedToast,
  openedLock,
  passagesAsShown,
  resumeDrawingBoard,
  shownLockStatus,
  textLocked,
  withoutLockedText,
} from './securityHelpers';
import {
  agentsListOrder,
  attachmentsLoadGuard,
  calendarLoadGuard,
  calendarPickGuard,
  cancelPendingDerivedRefresh,
  canvasLoadGuard,
  CLOSED_DRAWING_BOARD,
  conflictsGuard,
  contributionsGuard,
  currentMonthRange,
  currentTargetFromState,
  DEFAULT_SYNC_STATUS,
  DEFAULT_TASK_COUNTS,
  extensionsGuard,
  extTimersGuard,
  followBoard,
  getBoundStore,
  habitsPatch,
  HEARD_WHILE_AWAY,
  keepQuitDraftsAgain,
  macrosGuard,
  monthRangeForIsoDate,
  normalizeSyncStatus,
  normalizeUpcomingReminderCountdown,
  NOTHING_OF_A_PAGE,
  orNull,
  orVoid,
  readCanvas,
  rt,
  targetIsEnabled,
  tasksLoadGuard,
} from './shared';
import type {
  AppState,
  CommentsBlockFilter,
  FolderModalState,
  PendingCommentBlock,
  StackedSidebarPage,
  StoreSetter,
} from './types';

/** The files of the notebook at `vaultPath` changed: what is shown of them is read again. */
export function followNotebook(get: () => AppState, vaultPath: string): void {
  // A locked shell answers nothing of the notebook: `unlockVault` reads it again.
  if (get().lockStatus.locked) return;
  rt.isCoreBehindCanvas = false;
  readNotebookAgain(get, 'a change of its files');
  followHabits(get);
  // (The shell tells of a notebook it opened before it answers the call that opened it: the boards
  // here are of the one before then. Those of the new one follow the answer: `boardsFollowStore`.)
  if (vaultPath !== get().vaultPath) return;
  retryRefusedBoards();
  followBoard(get);
}

/**
 * Text typed and not saved yet goes into its note first: a replace, its preview and its undo work
 * on the files, and a file saved in between is one they leave alone.
 */
export async function saveOpenEditors(): Promise<void> {
  await settleWithin(flushActiveEdits(), 3000);
}

/**
 * Before another notebook is opened: what is typed goes into the one it was typed for, and the user
 * is asked about what cannot be saved, and about the drafts that are lost with it (`isLost`): those
 * of encrypted notes go with their keys, the others wait for their notebook, and so does a quick
 * capture, whatever it is for. `false`: they stay.
 */
export async function leaveNotebook(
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
export async function followConflicts(get: () => AppState): Promise<void> {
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

/**
 * Whether the event is about what this window shows. Every window hears of every notebook, and a
 * page's id is a path in its own (docs/TAURI.md "Each window has its notebook"). Another notebook, or
 * none, has the quick capture and the tray's calendar start again; a note's window stays as it is
 * until its own is open again.
 */
export function isAboutThisWindow(get: () => AppState, set: StoreSetter, event: ShellEvent): boolean {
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
export function startAgainWith(vaultPath: string, get: () => AppState, set: StoreSetter): void {
  set({ ...createVaultScopedResetState(vaultPath), vaultPath, ready: false });
  // (A start without a notebook would open the default one.)
  if (vaultPath) void get().bootstrap();
}

/** The notebook of this note's window is open again: what waited here is saved, the note read. */
export async function goOnInNotebook(get: () => AppState, set: StoreSetter): Promise<void> {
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
export async function readAppLock(get: () => AppState, set: StoreSetter): Promise<void> {
  const { client } = get();
  if (!client) return;
  const asked = askLock();
  const status = await client.call('lock.status', {}).catch(orNull('lock.status'));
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
  if (rt.listsBehindLock === get().vaultPath) {
    set((state) => ({ openedBehindLock: state.openedBehindLock + 1 }));
    readListsBehindLock(client, get, set).catch((err: unknown) => {
      const reason = normalizeRpcError(err).message;
      void diagLogEvent('app', 'warning', `the lists were not read after the unlock: ${reason}`);
    });
  } else if (rt.refusedByLock.size > 0) {
    // (Both swallow a refusal and note it again.)
    const again = [...rt.refusedByLock];
    rt.refusedByLock.clear();
    for (const list of again) void get()[list]();
  }
}

/** `refreshCoreData` after something that is done, for a caller that does not wait for it. */
export function readNotebookAgain(get: () => AppState, after: string): void {
  get()
    .refreshCoreData()
    .catch((err: unknown) => notebookNotRead(after, err));
}

export function notebookNotRead(after: string, err: unknown): void {
  const reason = normalizeRpcError(err).message;
  void diagLogEvent('app', 'warning', `the notebook was not read after ${after}: ${reason}`);
}

/**
 * The checks of the habits stand in the notes: the Habits view that is open reads them again with
 * the notebook. (Opening the view reads them, too.)
 */
export function followHabits(get: () => AppState): void {
  if (get().activeDestination === 'habits') void get().loadHabits();
}

/** What a notebook takes with it when the one at `nextVaultPath` (`''`: none) opens. */
export function createVaultScopedResetState(nextVaultPath: string) {
  // The lists below are emptied: an answer still on its way is for the notebook that is left.
  macrosGuard.invalidate();
  extensionsGuard.invalidate();
  contributionsGuard.invalidate();
  rt.luauFollowed = { key: '', ran: false };
  rt.suspendedDrawingBoard = null;
  // The shell forgets every key when another notebook opens or this one closes, not when the same
  // one is opened again (`same_vault_refresh`). What held a secret goes with the keys, and an
  // answer about the lock asked for before is about the notebook that is left.
  const { vaultPath, lockStatus, toasts, activeCanvas, activeTimers, primaryTimerId } =
    getBoundStore().getState();
  const keysGone = nextVaultPath !== vaultPath;
  if (keysGone) {
    forgetSecretSessionDrafts();
    extTimersGuard.invalidate();
    const { asked } = rt.lockOrder;
    Object.assign(rt.lockOrder, { status: asked, keys: asked, unlocked: asked, opened: asked });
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

/**
 * The second phase of `bootstrap()`: the data of every view but the first one, asked for after
 * the store is `ready` and applied as each answer arrives. An answer is dropped when a newer
 * `bootstrap()` (or `dispose`) came since, when another notebook was opened, or when the view's
 * own loader has fetched the same data after this phase started (a navigation to Tasks, the
 * Calendar or Attachments never has its newer answer overwritten by this older one).
 */
export async function hydrateBootstrapData(args: {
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
    jobs.push(get().loadAiConfig().catch(orVoid('hydrateBootstrapData.loadAiConfig')));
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
          }).catch(orVoid('reconcileDisabledExtensionState'));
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

/** The first look at a notebook that was opened. `false`: it is locked, and read after the unlock. */
export async function readOpenedNotebook(
  client: BrulionClient,
  get: () => AppState,
  set: StoreSetter,
  dayTicket: LatestTicket,
): Promise<boolean> {
  const { vaultPath } = get();
  rt.listsBehindLock = vaultPath;
  rt.isJournalBehindLock = false;
  try {
    await get().refreshCoreData();
  } catch (err) {
    if (normalizeRpcError(err).code !== 'locked') {
      // (No lock refused it: a later one is an ordinary lock, whose unlock makes nothing anew.)
      rt.listsBehindLock = null;
      throw err;
    }
    return false;
  }
  await reloadVaultSecondaryData(client, vaultPath, get, set, dayTicket);
  return rt.listsBehindLock !== vaultPath;
}

export async function readListsBehindLock(
  client: BrulionClient,
  get: () => AppState,
  set: StoreSetter,
): Promise<void> {
  // (A page of the notebook before it is no page of this one. First of all: later the user may have
  // opened something else.)
  if (rt.isJournalBehindLock || (get().activeDestination === 'page' && !get().activePageId)) {
    await get().navigate({ destination: 'journal' });
    rt.isJournalBehindLock = false;
  }
  // (`AppShell` asked for these two when the notebook changed, and was refused as well. Before the
  // rest, so a lock that comes meanwhile is met by the lists below too, and all is read after the
  // unlock.)
  await Promise.all([get().loadUserMacros(), get().loadExtensionContributions()]);
  if (rt.listsBehindLock !== get().vaultPath || get().lockStatus.locked) return;
  await reloadVaultSecondaryData(client, get().vaultPath, get, set, calendarPickGuard.begin());
}

export async function reloadVaultSecondaryData(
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
    client.call('lock.status', {}).catch(orNull('lock.status')),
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
  if (!isRefused && rt.listsBehindLock === expectedVaultPath) rt.listsBehindLock = null;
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
export function reloadListsOfReopenedVault(prevVaultPath: string, get: () => AppState): void {
  if (get().vaultPath !== prevVaultPath) return;
  void get().loadUserMacros();
  void get().loadExtensionContributions();
  followBoard(get);
}

export async function refreshLocalizedData(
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
    client.call('tabs.state', {}).catch(orNull('tabs.state')),
    client.call('sync.status', {}).catch(orNull('sync.status')),
    client.call('notifications.list', {}).catch(orNull('notifications.list')),
    client.call('extensions.list', {}).catch(orNull('extensions.list')),
    client.call('extensions.contributions', {}).catch(orNull('extensions.contributions')),
    client.call('io.formats', {}).catch(orNull('io.formats')),
    hasVault ? client.call('tree.list', {}).catch(orNull('tree.list')) : Promise.resolve(null),
    hasVault ? client.call('journal.list', {}).catch(orNull('journal.list')) : Promise.resolve(null),
    hasVault
      ? client.call('tasks.list', effectiveTaskParams).catch(orNull('tasks.list'))
      : Promise.resolve(null),
    hasVault
      ? client
          .call('calendar.range', {
            start: calQuery.start,
            end: calQuery.end,
            view: calQuery.view,
          })
          .catch(orNull('calendar.range'))
      : Promise.resolve(null),
    hasVault
      ? client
          .call('journal.dayContext', currentTodayIso ? { date: currentTodayIso } : {})
          .catch(orNull('journal.dayContext'))
      : Promise.resolve(null),
    hasVault ? client.call('pages.listMeta', {}).catch(orNull('pages.listMeta')) : Promise.resolve(null),
    hasVault ? client.call('periodic.list', {}).catch(orNull('periodic.list')) : Promise.resolve(null),
    hasVault ? client.call('habits.summary', {}).catch(orNull('habits.summary')) : Promise.resolve(null),
    hasVault ? client.call('flashcards.due', {}).catch(orNull('flashcards.due')) : Promise.resolve(null),
    hasVault ? client.call('gym.summary', {}).catch(orNull('gym.summary')) : Promise.resolve(null),
    hasVault ? client.call('templates.list', {}).catch(orNull('templates.list')) : Promise.resolve(null),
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
        client.call('page.read', { pageId: activePageId }).catch(orNull('page.read')),
        client.call('page.backlinks', { pageId: activePageId }).catch(orNull('page.backlinks')),
        client.call('page.outline', { pageId: activePageId }).catch(orNull('page.outline')),
        client.call('page.richBlocks', { pageId: activePageId }).catch(orNull('page.richBlocks')),
        client.call('stats.summary', { pageId: activePageId }).catch(orNull('stats.summary')),
        client.call('encryption.status', { pageId: activePageId }).catch(orNull('encryption.status')),
        client.call('comments.list', { pageId: activePageId }).catch(orNull('comments.list')),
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

/**
 * `lock.changed`: the app was locked or unlocked, here or in another window. A lock is on the
 * screen at once. The rest — the hint, the wait after wrong PINs, and that the app is open — is
 * what the shell says when it is asked: two events may come in the other order.
 */
export function followAppLock(get: () => AppState, set: StoreSetter, locked: boolean): void {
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
    rt.lastLockActivityAt = Date.now();
  }
  void readAppLock(get, set);
}

