import { useEffect, useId, useRef } from 'react';

/**
 * Unified top-of-stack overlay coordinator for modals, drawers, popovers, and full-screen gates
 * (Intro / Start screen).
 *
 * Guarantees:
 * - Only the topmost overlay reacts to `Escape` and `Tab` focus-trapping (fixing stacked modals
 *   closing together or fighting over focus).
 * - Inner controls (inline rename inputs, dropdowns) can swallow `Escape` by calling
 *   `event.preventDefault()` — the stack checks `event.defaultPrevented` first in the bubble phase.
 * - Tests dispatching `Escape` directly on `window` or `document` continue to pass because `window`
 *   still receives the event cleanly.
 * - Full-screen `blocking` overlays (Intro, Start screen) let global shortcut handlers know that
 *   background shortcuts must be suppressed.
 */

export interface OverlayEntry {
  id: string;
  /** True when the overlay obscures the workspace (e.g. Intro, Start screen, Modal). */
  blocking: boolean;
  /** Names the control under it and takes no focus (a tooltip): nothing has to give way to it. */
  passive?: boolean;
  /** Optional Escape handler; return `true` to indicate Escape was handled/consumed. */
  onEscape?: () => boolean | void;
  /** Optional Tab handler (focus trap) invoked only when this overlay is on top. */
  onTab?: (event: KeyboardEvent) => void;
}

const stack: OverlayEntry[] = [];
const openListeners = new Set<() => void>();
let listenerInstalled = false;

function handleWindowKeyDown(event: KeyboardEvent): void {
  if (stack.length === 0) return;
  const top = stack[stack.length - 1];
  if (!top) return;

  if (event.key === 'Escape') {
    if (event.defaultPrevented) return;
    if (top.onEscape) {
      const handled = top.onEscape();
      if (handled !== false) {
        event.preventDefault();
        event.stopImmediatePropagation();
      }
    }
    return;
  }

  if (event.key === 'Tab') {
    for (let i = stack.length - 1; i >= 0; i -= 1) {
      const entry = stack[i];
      if (!entry) continue;
      if (entry.onTab) {
        entry.onTab(event);
        return;
      }
      if (entry.blocking) return;
    }
  }
}

function ensureListenerInstalled(): void {
  if (listenerInstalled || typeof window === 'undefined') return;
  // Register on `window` in bubble phase at module import time — BEFORE any view or AppShell
  // registers its own `window` keydown listeners — so inner DOM controls inside modals can still
  // consume Escape via `event.preventDefault()`, while Escape from a modal never leaks to views
  // (like AllPagesView) behind it.
  window.addEventListener('keydown', handleWindowKeyDown);
  listenerInstalled = true;
}

ensureListenerInstalled();

/** Push an overlay entry onto the stack and return a cleanup function that removes it. */
export function pushOverlay(entry: OverlayEntry): () => void {
  ensureListenerInstalled();
  const idx = stack.findIndex((item) => item.id === entry.id);
  if (idx >= 0) {
    stack.splice(idx, 1);
  }
  stack.push(entry);
  if (!entry.passive) {
    for (const listener of openListeners) listener();
  }
  return () => {
    const pos = stack.findIndex((item) => item.id === entry.id);
    if (pos >= 0) {
      stack.splice(pos, 1);
    }
  };
}

/** Current number of active overlays on the stack. */
export function overlayDepth(): number {
  return stack.length;
}

/** Whether any blocking overlay (modal, Intro, Start screen) is currently open. */
export function hasBlockingOverlay(): boolean {
  return stack.some((entry) => entry.blocking);
}

/** Whether a menu or a popover is open above whatever dialog there is. */
export function hasOpenPopup(): boolean {
  for (let i = stack.length - 1; i >= 0; i -= 1) {
    const entry = stack[i]!;
    if (entry.blocking) return false;
    if (!entry.passive) return true;
  }
  return false;
}

/** Calls `listener` whenever an overlay (not a tooltip) opens; returns the unsubscribe. */
export function onOverlayOpen(listener: () => void): () => void {
  openListeners.add(listener);
  return () => {
    openListeners.delete(listener);
  };
}

/** Whether `id` is currently the topmost entry on the overlay stack. */
export function isTopOverlay(id: string): boolean {
  return stack.length > 0 && stack[stack.length - 1]?.id === id;
}

/** Reset the stack (for test isolation only). */
export function resetOverlayStackForTests(): void {
  stack.length = 0;
}

/** React hook that keeps an overlay registered on the stack while `open` is true. */
export function useOverlay(
  open: boolean,
  options: {
    blocking?: boolean;
    passive?: boolean;
    onEscape?: () => boolean | void;
    onTab?: (event: KeyboardEvent) => void;
  } = {},
): string {
  const id = useId();
  const onEscapeRef = useRef(options.onEscape);
  const onTabRef = useRef(options.onTab);
  onEscapeRef.current = options.onEscape;
  onTabRef.current = options.onTab;
  const blocking = options.blocking ?? true;
  const passive = options.passive ?? false;
  const hasOnTab = options.onTab !== undefined;

  useEffect(() => {
    if (!open) return;
    return pushOverlay({
      id,
      blocking,
      passive,
      onEscape: () => {
        if (!onEscapeRef.current) return false;
        return onEscapeRef.current();
      },
      onTab: hasOnTab
        ? (event) => {
            onTabRef.current?.(event);
          }
        : undefined,
    });
  }, [open, id, blocking, passive, hasOnTab]);

  return id;
}
