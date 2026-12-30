import type { ToastItem } from '@/components';
import { holdsNotSavedText } from '@/shell/draftFlush';
import {
  ACTION_TOAST_DURATION_MS,
  clearToastTimer,
  DEFAULT_TOAST_DURATION_MS,
  MAX_VISIBLE_TOASTS,
  rt,
  TOAST_DEDUP_WINDOW_MS,
  toastDedupKey,
} from './shared';
import type { AppState, SliceCreator } from './types';

export const createUiSlice: SliceCreator<Pick<
  AppState,
  'loadNotifications' | 'markAllNotificationsRead' | 'toggleSidebar' | 'toggleInspector' | 'toggleStackedTabs' | 'toggleSplitDirection' | 'setInspectorTab' | 'toggleFocusMode' | 'setFocusMode' | 'setMobileDrawerOpen' | 'setMobileInspectorOpen' | 'setPaletteOpen' | 'setSwitcherOpen' | 'setShortcutsOpen' | 'setConflictModalOpen' | 'setVaultSwitcherOpen' | 'setFolderModal' | 'setGlobalReplaceOpen' | 'setNotificationsOpen' | 'setMaintenanceModalOpen' | 'openMaintenanceTab' | 'setTemplatePickerOpen' | 'setAppLockModalOpen' | 'setComponentGalleryOpen' | 'setIntroOpen' | 'setStartScreenOpen' | 'setPendingNotebookStyle' | 'setLogsOpen' | 'openQuickCapture' | 'closeQuickCapture' | 'setTrayPreviewOpen' | 'pushToast' | 'dismissToast'
>> = (set, get) => ({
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

  pushToast: (toast) => {
      const now = Date.now();
      const key = toastDedupKey(toast);
      for (const [sig, ts] of rt.recentToastSignatures) {
        if (now - ts >= TOAST_DEDUP_WINDOW_MS) {
          rt.recentToastSignatures.delete(sig);
        }
      }
  
      const currentToasts = get().toasts;
      const hasVisibleMatch = currentToasts.some(
        (existing) => existing.id === toast.id || toastDedupKey(existing) === key,
      );
      const lastPushedAt = rt.recentToastSignatures.get(key);
      if (!hasVisibleMatch && lastPushedAt !== undefined && now - lastPushedAt < TOAST_DEDUP_WINDOW_MS) {
        return;
      }
  
      rt.recentToastSignatures.set(key, now);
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
          rt.toastTimers.delete(toast.id);
          set((s) => ({
            toasts: s.toasts.filter((t) => t.id !== toast.id),
          }));
        }, durationMs);
        rt.toastTimers.set(toast.id, timer);
      }
    },

  dismissToast: (id) => {
      clearToastTimer(id);
      set((s) => {
        const target = s.toasts.find((t) => t.id === id);
        if (target) {
          rt.recentToastSignatures.delete(toastDedupKey(target));
        }
        return {
          toasts: s.toasts.filter((t) => t.id !== id),
        };
      });
    },
});
