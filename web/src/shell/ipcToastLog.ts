/**
 * The toasts the window showed, for the remote control's `state` (`lastToasts`, docs/CLI.md
 * "Remote control"). Kept from the start of the page — a toast may come and go before the
 * first request of the remote control loads its DOM bridge (`ipcDomBridge.ts`, a chunk of its
 * own) — and small enough to live in the entry chunk.
 */

import { useAppStore } from '@/store/appStore';

export interface ToastRecord {
  text: string;
  kind: string;
  at: string;
}

const toastLog: ToastRecord[] = [];
const loggedToasts = new Set<string>();

/** Notes the toasts shown now that were not noted yet. */
export function logToasts(): void {
  for (const toast of useAppStore.getState().toasts) {
    if (!loggedToasts.has(toast.id)) {
      loggedToasts.add(toast.id);
      toastLog.push({ text: toast.message, kind: toast.tone ?? 'neutral', at: new Date().toISOString() });
      if (toastLog.length > 20) {
        toastLog.shift();
      }
    }
  }
}

/** The last toasts shown, oldest first. */
export function lastToasts(count: number): ToastRecord[] {
  logToasts();
  return toastLog.slice(-count);
}

/** Notes every toast from now on; answers how to stop. Called by the main window's shell. */
export function startIpcToastLog(): () => void {
  logToasts();
  return useAppStore.subscribe((state, previous) => {
    if (state.toasts !== previous.toasts) {
      logToasts();
    }
  });
}
