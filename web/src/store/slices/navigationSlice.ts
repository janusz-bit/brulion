import { diagLogEvent, normalizeRpcError } from '@/rpc';
import { findVaultAttachment } from '@/shell/assetUrls';
import { isExtensionEnabled } from '@/shell/destinations';
import { NON_NOTE_FILE_RE, resolvePageByWikilink, wikiLinkPagePart } from '@/shell/fuzzy';
import { leaveSources } from '@/shell/sourceSaves';
import { reconcileDisabledExtensionState } from './extensionsHelpers';
import {
  answeredLock,
  askLock,
  blankLockedPage,
  isOpenEncryptedPage,
  passagesAsShown,
  withoutLockedText,
} from './securityHelpers';
import {
  calendarPickGuard,
  cancelPendingDerivedRefresh,
  cancelScrollToFragment,
  currentMonthRange,
  currentTargetFromState,
  DRAWING_FILE_RE,
  drawingErrorOpensBoard,
  drawingOpenGuard,
  drawingPageOf,
  executeDerivedRefresh,
  isInMainView,
  isInSplitPane,
  logSwallowedError,
  monthRangeForIsoDate,
  navGuard,
  navigationLeaves,
  NOTHING_OF_A_PAGE,
  orNull,
  orVoid,
  resolveSpecialFileRoute,
  rt,
  sayCanvasNotOpened,
  scheduleScrollToFragment,
  scrollToDomFragment,
  splitPaneGuard,
  stripPageTargetFragment,
  targetIsEnabled,
} from './shared';
import type { AppState, InspectorTab, SliceCreator, StackedSidebarPage } from './types';

export const createNavigationSlice: SliceCreator<Pick<
  AppState,
  'navigate' | 'goBack' | 'goForward' | 'selectTab' | 'closeTab' | 'openPage' | 'clearPendingJumpLine' | 'openJournalDay' | 'followLink' | 'setActiveTag' | 'setActiveBasePath' | 'setArrivedFromPage' | 'openInSplitPane' | 'closeSplitPane' | 'swapSplitPane' | 'pushToSidebarStack' | 'toggleStackCard' | 'removeFromSidebarStack' | 'clearSidebarStack'
>> = (set, get) => ({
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
        const pending = rt.pendingDerivedRefresh;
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
              client.call('page.richBlocks', { pageId: target.pageId }).catch(orNull('page.richBlocks')),
              client.call('stats.summary', { pageId: target.pageId }).catch(orNull('stats.summary')),
              client.call('encryption.status', { pageId: target.pageId }).catch(orNull('encryption.status')),
              client.call('comments.list', { pageId: target.pageId }).catch(orNull('comments.list')),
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
              lockAsked >= rt.lockOrder.opened &&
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
          .catch(orVoid('graph.data'));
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
              } catch (err) {
    logSwallowedError('navigationSlice.followLink: Ignore ref lookup failures and fall through to same-page scroll attempt', err);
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
        } catch (err) {
    logSwallowedError('navigationSlice.followLink: Ignore attachment list errors', err);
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

  setActiveBasePath: (path) => set({ activeBasePath: path }),

  setArrivedFromPage: (origin) => set({ arrivedFromPage: origin }),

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
      } catch (err) {
    logSwallowedError('navigationSlice.openInSplitPane: Ignore if page no longer exists', err);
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
});
