import { useEffect, useRef } from 'react';
import { setAndroidBackHandlerEnabled } from '@/rpc/nativeBridge';
import { useAppStore } from '@/store/appStore';

/**
 * Priority tiers for local transient Android Back handlers.
 * Higher values run first; within the same tier, most-recently-registered wins (LIFO).
 */
export const BACK_PRIORITY = {
  POPOVER: 100,
  MODAL: 90,
  EDITOR_MENU: 80,
  BLOCK_ZOOM: 60,
  EDITOR_FOCUS: 50,
} as const;

export type AndroidBackHandler = () => boolean | void;

interface BackEntry {
  id: number;
  priority: number;
  order: number;
  handler: AndroidBackHandler;
}

declare global {
  interface Window {
    __BRULION_HANDLE_ANDROID_BACK__?: () => boolean;
  }
}

let nextEntryId = 1;
let nextOrder = 1;
const entries = new Map<number, BackEntry>();
const registryListeners = new Set<() => void>();

function notifyRegistryChange(): void {
  for (const listener of registryListeners) {
    listener();
  }
}

export function registerAndroidBackHandler(
  priority: number,
  handler: AndroidBackHandler,
): () => void {
  const id = nextEntryId++;
  entries.set(id, { id, priority, order: nextOrder++, handler });
  notifyRegistryChange();
  return () => {
    if (entries.delete(id)) {
      notifyRegistryChange();
    }
  };
}

export function hasRegisteredAndroidBackHandlers(): boolean {
  return entries.size > 0;
}

/**
 * Registers a local overlay/menu/transient state to be dismissed by Android's system Back
 * button or predictive-back gesture while `active` is true.
 */
export function useAndroidBackHandler(
  active: boolean,
  priority: number,
  handler: AndroidBackHandler,
): void {
  const handlerRef = useRef(handler);
  handlerRef.current = handler;

  useEffect(() => {
    if (!active) return;
    return registerAndroidBackHandler(priority, () => handlerRef.current());
  }, [active, priority]);
}

function getSortedEntries(): BackEntry[] {
  return [...entries.values()].sort((a, b) => {
    if (b.priority !== a.priority) return b.priority - a.priority;
    return b.order - a.order;
  });
}

type AppStoreState = ReturnType<typeof useAppStore.getState>;

/**
 * Computes whether pressing Android Back should currently be handled inside Brulion rather
 * than exiting/backgrounding the activity. Kept strictly false on the lock screen and on the
 * root Journal screen with no open overlays or navigation history so Android 14–16 predictive
 * back-to-home works natively.
 */
export function computeCanHandleAndroidBack(state: AppStoreState): boolean {
  if (state.lockStatus.locked) {
    return false;
  }
  if (entries.size > 0) {
    return true;
  }
  if (
    state.drawingBoardOpen ||
    state.themePagesModalOpen ||
    state.appLockModalOpen ||
    state.templatePickerOpen ||
    state.maintenanceModalOpen ||
    state.shortcutsOpen ||
    state.conflictModalOpen ||
    state.globalReplaceOpen ||
    state.vaultSwitcherOpen ||
    state.paletteOpen ||
    state.switcherOpen ||
    state.notificationsOpen ||
    state.mobileInspectorOpen ||
    state.mobileDrawerOpen ||
    state.focusMode
  ) {
    return true;
  }
  if (state.historyBack.length > 0) {
    return true;
  }
  return state.activeDestination !== 'journal';
}

/**
 * Executes one Android Back step in strict UX priority order:
 * 1. Never dismisses an active App Lock screen (returns `false` so OS backgrounds the app).
 * 2. Local overlays/popovers/modals/zoom/editor focus registered via `useAndroidBackHandler`.
 * 3. Global store modals & popovers (Command Palette, Quick Switcher, Vaults, Notifications, etc.).
 * 4. Mobile Inspector drawer, then Mobile Navigation drawer.
 * 5. Focus mode.
 * 6. In-app navigation history (`goBack()`).
 * 7. Non-root destination → return to start destination (`journal`).
 * 8. Otherwise returns `false` so Android performs its native back/exit behavior.
 */
export function handleAndroidBack(): boolean {
  const state = useAppStore.getState();

  if (state.lockStatus.locked) {
    return false;
  }

  for (const entry of getSortedEntries()) {
    const consumed = entry.handler();
    if (consumed !== false) {
      return true;
    }
  }

  if (state.drawingBoardOpen) {
    state.closeDrawingBoard();
    return true;
  }
  if (state.themePagesModalOpen) {
    state.setThemePagesModalOpen(false);
    return true;
  }
  if (state.appLockModalOpen) {
    state.setAppLockModalOpen(false);
    return true;
  }
  if (state.templatePickerOpen) {
    state.setTemplatePickerOpen(false);
    return true;
  }
  if (state.maintenanceModalOpen) {
    state.setMaintenanceModalOpen(false);
    return true;
  }
  if (state.shortcutsOpen) {
    state.setShortcutsOpen(false);
    return true;
  }
  if (state.conflictModalOpen) {
    state.setConflictModalOpen(false);
    return true;
  }
  if (state.globalReplaceOpen) {
    state.setGlobalReplaceOpen(false);
    return true;
  }
  if (state.vaultSwitcherOpen) {
    state.setVaultSwitcherOpen(false);
    return true;
  }
  if (state.paletteOpen) {
    state.setPaletteOpen(false);
    return true;
  }
  if (state.switcherOpen) {
    state.setSwitcherOpen(false);
    return true;
  }
  if (state.notificationsOpen) {
    state.setNotificationsOpen(false);
    return true;
  }
  if (state.mobileInspectorOpen) {
    state.setMobileInspectorOpen(false);
    return true;
  }
  if (state.mobileDrawerOpen) {
    state.setMobileDrawerOpen(false);
    return true;
  }
  if (state.focusMode) {
    state.setFocusMode(false);
    return true;
  }
  if (state.historyBack.length > 0) {
    void state.goBack();
    return true;
  }
  if (state.activeDestination !== 'journal') {
    void state.navigate({ destination: 'journal' }, { recordHistory: false });
    return true;
  }

  return false;
}

let wantedNative: boolean | null = null;
let tellingNative = false;

/**
 * Tells the plugin whether Back is the app's, one command at a time: two sent at once may arrive in
 * the other order, and with the older answer last Back closed the app instead of the open sheet.
 */
export async function tellNativeBack(enabled: boolean): Promise<void> {
  wantedNative = enabled;
  if (tellingNative) return;
  tellingNative = true;
  try {
    while (wantedNative !== null) {
      const next: boolean = wantedNative;
      wantedNative = null;
      await setAndroidBackHandlerEnabled(next);
    }
  } finally {
    tellingNative = false;
  }
}

/**
 * Mounts the global `window.__BRULION_HANDLE_ANDROID_BACK__` hook and keeps native Android
 * `OnBackPressedCallback` enablement synchronized with Brulion's live overlay & navigation state.
 */
export function useAndroidBackSync(): void {
  useEffect(() => {
    if (typeof window === 'undefined') return;
    window.__BRULION_HANDLE_ANDROID_BACK__ = handleAndroidBack;

    let lastSent: boolean | null = null;
    const syncNative = (force = false) => {
      const enabled = computeCanHandleAndroidBack(useAppStore.getState());
      if (!force && enabled === lastSent) return;
      lastSent = enabled;
      void tellNativeBack(enabled);
    };

    const handleStoreOrRegistry = () => syncNative(false);
    const handleVisibilityChange = () => {
      if (typeof document !== 'undefined' && document.visibilityState === 'visible') {
        syncNative(true);
      }
    };
    const handleWindowFocus = () => {
      syncNative(true);
    };

    const unsubscribeStore = useAppStore.subscribe(handleStoreOrRegistry);
    registryListeners.add(handleStoreOrRegistry);
    if (typeof document !== 'undefined') {
      document.addEventListener('visibilitychange', handleVisibilityChange);
    }
    window.addEventListener('focus', handleWindowFocus);
    syncNative(true);

    return () => {
      unsubscribeStore();
      registryListeners.delete(handleStoreOrRegistry);
      if (typeof document !== 'undefined') {
        document.removeEventListener('visibilitychange', handleVisibilityChange);
      }
      window.removeEventListener('focus', handleWindowFocus);
      if (window.__BRULION_HANDLE_ANDROID_BACK__ === handleAndroidBack) {
        delete window.__BRULION_HANDLE_ANDROID_BACK__;
      }
      if (lastSent) {
        void tellNativeBack(false);
      }
    };
  }, []);
}
