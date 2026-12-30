import { translate, translatePlural } from '@/i18n';
import { normalizeRpcError } from '@/rpc';
import { createNewPage as createNewPageRpc } from '@/rpc/createNewPage';
import { sentIsSaved } from '@/shell/androidRetire';
import { flushActiveEdits, settleWithin } from '@/shell/draftFlush';
import { leaveSources } from '@/shell/sourceSaves';
import { reconcileDisabledExtensionState } from './extensionsHelpers';
import {
  answeredLock,
  askLock,
  dayWithBlocks,
  lockedSince,
  shownProperties,
  unlockedSince,
  withoutLockedText,
} from './securityHelpers';
import {
  isDay,
  isInMainView,
  leaveDeletedPages,
  navGuard,
  nextWidgetRevisionPatch,
  orNull,
  pageGotAnotherId,
  rt,
  targetIsEnabled,
} from './shared';
import type { AppState, SliceCreator } from './types';
import { notebookNotRead, readNotebookAgain } from './vaultHelpers';

export const createPagesSlice: SliceCreator<Pick<
  AppState,
  'fetchPageRichBlocks' | 'loadPageRichBlocks' | 'createPage' | 'createNewPage' | 'createFolder' | 'renameFolder' | 'moveFolder' | 'deleteFolder' | 'renamePage' | 'movePage' | 'togglePageFavorite' | 'setPageProperty' | 'deletePageProperty' | 'savePageContent' | 'deletePage' | 'setPendingCommentQuote' | 'setPendingCommentBlock' | 'setCommentsBlockFilter' | 'loadTrash' | 'restoreTrashItem' | 'deleteTrashPermanent' | 'emptyTrash' | 'loadPageHistory' | 'readPageHistorySnapshot' | 'restorePageHistorySnapshot' | 'clearActiveHistoryRead' | 'loadCleanupScan' | 'trashCleanupItems' | 'loadPeriodicNotes' | 'openPeriodicNote' | 'loadTemplates' | 'createPageFromTemplate' | 'saveTemplateFromPage' | 'loadStatsSummary' | 'setActivePageStats' | 'loadPageComments' | 'addPageComment' | 'resolvePageComment' | 'deletePageComment' | 'loadPagesMeta' | 'runPagesBulkAction'
>> = (set, get) => ({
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
            client.call('page.richBlocks', { pageId: updated.id }).catch(orNull('page.richBlocks')),
            client.call('stats.summary', { pageId: updated.id }).catch(orNull('stats.summary')),
            client.call('encryption.status', { pageId: updated.id }).catch(orNull('encryption.status')),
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

  setPendingCommentQuote: (quote) => set({ pendingCommentQuote: quote }),

  setPendingCommentBlock: (block) => set({ pendingCommentBlock: block }),

  setCommentsBlockFilter: (filter) => set({ commentsBlockFilter: filter }),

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
        client.call('page.richBlocks', { pageId: restored.id }).catch(orNull('page.richBlocks')),
        client.call('stats.summary', { pageId: restored.id }).catch(orNull('stats.summary')),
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
      const scan = ++rt.cleanupScanNumber;
      const res = await client.call('cleanup.scan', {});
      // An answer about another notebook, or one a later scan has overtaken, is not shown.
      if (scan !== rt.cleanupScanNumber || get().client !== client || get().vaultPath !== vaultPath) return;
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
});
