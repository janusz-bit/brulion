import { translate, translatePlural } from '@/i18n';
import {
  getSyncConfig,
  normalizeRpcError,
  runNativeSync,
  syncCancel,
  syncClearHistory,
  syncGetHistory,
  syncGetPendingDeletions,
  syncKeychainStatus,
  syncResolveDeletionGuard,
} from '@/rpc';
import { conflictsGuard, logSwallowedError, normalizeSyncStatus } from './shared';
import type { AppState, SliceCreator } from './types';

export const createSyncSlice: SliceCreator<Pick<
  AppState,
  'setPendingPairOffer' | 'triggerSync' | 'cancelSync' | 'setSyncProgress' | 'setSyncDeletionGuardOpen' | 'loadSyncPendingDeletions' | 'resolveSyncDeletionGuard' | 'loadSyncHistory' | 'clearSyncHistory' | 'loadSyncKeychainStatus' | 'dismissSyncRecoveryKey' | 'loadConflicts' | 'resolveConflict'
>> = (set, get) => ({
  setPendingPairOffer: (offer) => set({ pendingPairOffer: offer }),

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
        } catch (err) {
    logSwallowedError('syncSlice.resolveConflict: Tab may already have been closed by the backend', err);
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
});
