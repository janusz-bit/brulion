import { diagLogEvent, normalizeRpcError } from '@/rpc';
import { releaseCaptureDrafts } from '@/shell/captureDraft';
import { settleWithin } from '@/shell/draftFlush';
import { clearExtensionNotifyToasts, clearExtensionTimersPatch } from './extensionsHelpers';
import {
  answeredLock,
  askLock,
  encryptedTextUse,
  flushActiveEditsBeforeLock,
  flushEditsOfLockedNotes,
  lockDrawingBoard,
  lockedSince,
  locksEveryEncryptedNote,
  openedLock,
  openedPassage,
  scrubLockedNotes,
  showConvertedNote,
  shownLockStatus,
  showNotesLocked,
  showsEncryptedText,
  textLocked,
} from './securityHelpers';
import { cancelPendingDerivedRefresh, extTimersGuard, logSwallowedError, orNull, rt } from './shared';
import type { AppState, SliceCreator } from './types';
import { readAppLock } from './vaultHelpers';

export const createSecuritySlice: SliceCreator<Pick<
  AppState,
  'requestInlineEncrypt' | 'clearPendingInlineEncrypt' | 'loadLockStatus' | 'lockVault' | 'unlockVault' | 'configureAppLock' | 'reportLockActivity' | 'askEncryptedNotesLock' | 'loadPageEncryptionStatus' | 'unlockEncryptedNote' | 'lockEncryptedNote' | 'encryptNote' | 'decryptNotePermanently' | 'encryptInlinePassage' | 'decryptInlinePassage'
>> = (set, get) => ({
  requestInlineEncrypt: (pageId, text) => set({ pendingInlineEncrypt: { pageId, text } }),

  clearPendingInlineEncrypt: () => set({ pendingInlineEncrypt: null }),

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
        rt.lastLockActivityAt = Date.now();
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
        if (asked < rt.lockOrder.status) await get().loadLockStatus();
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
      if (event === 'background') rt.leavingTold = new Promise((resolve) => (toldNow = resolve));
      // (A return the shell hears of first locks nothing, and the leaving told after it leaves the
      // app in the background for good: no idle lock.)
      if (event === 'foreground') await settleWithin([rt.leavingTold], 1500);
      try {
        const { locked: prevLocked, idleTimeoutMinutes, lockOnBackground } = get().lockStatus;
        if (event === 'activity' || event === 'foreground') rt.lastLockActivityAt = Date.now();
        // An app that locks in the background does so before it is in front again; a tick locks it
        // when the user has been away for the time set. (A second's grace: the two clocks are not
        // one.)
        const idleMs = Date.now() - rt.lastLockActivityAt;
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
      } catch (err) {
    logSwallowedError('securitySlice.reportLockActivity: best-effort lock activity reporting failed', err);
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
        await rt.notesLockShown;
        if (asked > rt.lockOrder.opened && showsEncryptedText(get())) {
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
          client.call('page.richBlocks', { pageId }).catch(orNull('page.richBlocks')),
          client.call('stats.summary', { pageId }).catch(orNull('stats.summary')),
          client.call('encryption.status', { pageId }).catch(orNull('encryption.status')),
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
          .catch(orNull('encryption.status'));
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
          .catch(orNull('encryption.status'));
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
});
