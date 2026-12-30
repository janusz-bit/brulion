import { caldavSyncResultText } from '@/i18n/caldavSyncText';
import {
  caldavCreateEvent,
  caldavDeleteEvent,
  caldavGetConfig,
  caldavListEvents,
  caldavRsvpEvent,
  caldavSyncNow,
  caldavUpdateEvent,
  diagLogEvent,
  isTauriRuntime,
  normalizeRpcError,
  type RpcResult,
  type TasksListParams,
  type TasksListResult,
} from '@/rpc';
import { extVmListTimers, extVmStopTimer } from '@/rpc/nativeBridge';
import { isExtensionEnabled } from '@/shell/destinations';
import { clearExtensionTimersPatch, openExtensionPage, replaceExtensionTimers } from './extensionsHelpers';
import {
  calendarLoadGuard,
  calendarPickGuard,
  EXT_NOTIFY_TOAST_PREFIX,
  extTimersGuard,
  habitsPatch,
  logSwallowedError,
  nextWidgetRevisionPatch,
  orNull,
  relistExternalEvents,
  relistTasks,
  resyncAndroidCalendarAlarms,
  rt,
  taskListState,
  tasksLoadGuard,
} from './shared';
import type { AppState, GlobalTimerItem, SliceCreator } from './types';
import { notebookNotRead } from './vaultHelpers';

export const createPlanningSlice: SliceCreator<Pick<
  AppState,
  'snoozeReminder' | 'dismissMissedReminders' | 'loadTasks' | 'toggleTask' | 'updateTask' | 'getTasksTimeSummary' | 'loadSavedTaskQueries' | 'saveTaskQuery' | 'deleteTaskQuery' | 'addTask' | 'loadCalendar' | 'loadExternalCalendarEvents' | 'loadCaldavConfig' | 'setCaldavConfig' | 'syncCaldavNow' | 'createCaldavEvent' | 'updateCaldavEvent' | 'deleteCaldavEvent' | 'rsvpCaldavEvent' | 'setSelectedCalendarDate' | 'openGymShortcut' | 'loadFlashcards' | 'reviewFlashcard' | 'undoLastFlashcardReview' | 'loadFlashcardsStats' | 'loadFlashcardsSettings' | 'saveFlashcardsSettings' | 'fitFlashcardsFsrs' | 'loadHabits' | 'toggleHabit' | 'createHabit' | 'updateHabit' | 'deleteHabit' | 'logHabit' | 'loadGymSummary' | 'setGymUnit' | 'setGymRest' | 'logGymSet' | 'startGymPlan' | 'toggleGymExercise' | 'logGymWeight' | 'parseNaturalDate' | 'startGlobalTimer' | 'addTimerSeconds' | 'toggleTimerPause' | 'stopGlobalTimer' | 'restartGlobalTimer' | 'dismissGlobalTimer' | 'markGlobalTimerDone' | 'selectPrimaryTimer' | 'hydrateExtensionTimers' | 'applyExtensionTimersEvent' | 'handleExtensionNotifyEvent'
>> = (set, get) => ({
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
          .catch(orNull('journal.dayContext'));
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

  openGymShortcut: async () => {
      await get().navigate({ destination: 'gym' });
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
      } catch (err) {
    logSwallowedError('planningSlice.loadFlashcards: Extension may have been disabled mid-flight', err);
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
      } catch (err) {
    logSwallowedError('planningSlice.loadFlashcardsStats: Extension disabled', err);
  }
    },

  loadFlashcardsSettings: async () => {
      const { client, extensions } = get();
      if (!client || !isExtensionEnabled(extensions, 'fiszki')) return;
      try {
        const cfg = await client.call('flashcards.getSettings', {});
        set({ flashcardsSettings: cfg });
      } catch (err) {
    logSwallowedError('planningSlice.loadFlashcardsSettings: Extension disabled', err);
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
          ticks = rt.habitTicks;
          res = await client.call('habits.summary', {});
          if (get().vaultPath !== expectedVaultPath) return;
          // A day ticked meanwhile may not be in it yet.
        } while (ticks !== rt.habitTicks);
        set(habitsPatch(res));
      } catch (err) {
    logSwallowedError('planningSlice.loadHabits: Extension disabled', err);
  }
    },

  toggleHabit: async (habitId, date) => {
      const { client } = get();
      if (!client) return;
      const res = await client.call('habits.toggle', { habitId, date });
      rt.habitTicks += 1;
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
      rt.habitTicks += 1;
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
      } catch (err) {
    logSwallowedError('planningSlice.loadGymSummary: Extension disabled', err);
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

  parseNaturalDate: async (phrase, locale) => {
      const { client, language } = get();
      if (!client || !phrase.trim()) return null;
      try {
        return await client.call('dates.parse', { phrase, locale: locale ?? language });
      } catch {
        return null;
      }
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
});
