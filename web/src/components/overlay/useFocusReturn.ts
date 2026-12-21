import { useLayoutEffect, useRef, type RefObject } from 'react';

function isBlankFocus(el: Element | null): boolean {
  return el === null || el === document.body || el === document.documentElement;
}

function pickReturnTarget(
  candidate: Element | null,
  surface: HTMLElement | null,
): HTMLElement | null {
  return candidate instanceof HTMLElement &&
    !isBlankFocus(candidate) &&
    !surface?.contains(candidate)
    ? candidate
    : null;
}

const FALLBACK_ROW_SELECTORS = [
  'textarea:not([disabled])',
  'input:not([disabled])',
  '.task-check-btn:not([disabled])',
  '.block-bullet-btn:not([disabled])',
  'button:not([disabled])',
  '[tabindex]:not([tabindex="-1"])',
] as const;

function restoreFocusToTarget(target: HTMLElement): void {
  target.focus();
  if (!isBlankFocus(document.activeElement)) {
    return;
  }
  // When a hover/edit-revealed opener (e.g. mobile `.block-actions-btn`) hides to `display: none`
  // as its menu closes, fall back in selector-priority order to a visible focusable control in the
  // same block row.
  const row = target.closest('.block-row');
  if (!row) return;
  for (const selector of FALLBACK_ROW_SELECTORS) {
    const candidates = row.querySelectorAll<HTMLElement>(selector);
    for (const el of candidates) {
      if (el === target) continue;
      el.focus();
      if (!isBlankFocus(document.activeElement)) {
        return;
      }
    }
  }
}

/**
 * Remembers where the focus was when an overlay opened and gives it back when the overlay closes
 * (or unmounts): to `returnFocusTo` when given (the right-clicked row of a context menu), else to
 * the element focused at open. The focus is given back only when that element is still in the
 * document and the focus is inside the overlay or nowhere (`body`) — a user who clicked elsewhere
 * keeps their new focus, and a trigger that was unmounted (a row scrolled away) is not refocused.
 *
 * The pre-open `document.activeElement` is also snapshotted during render before React's
 * `commitMount` focuses any `<input autoFocus />` child inside the overlay.
 *
 * The same contract `Modal` has always kept; `Modal`, `Popover`, `Menu`, `BlockMenu` share this hook.
 */
export function useFocusReturn(
  open: boolean,
  surfaceRef: RefObject<HTMLElement | null>,
  returnFocusTo?: HTMLElement | null,
): void {
  const returnRef = useRef<HTMLElement | null>(null);
  const explicitRef = useRef<HTMLElement | null | undefined>(returnFocusTo);
  explicitRef.current = returnFocusTo;

  const committedOpenRef = useRef(false);
  const preOpenActiveRef = useRef<Element | null>(null);
  const interruptedInsideRef = useRef<HTMLElement | null>(null);

  // Snapshot `document.activeElement` before React commits `<input autoFocus />` children;
  // if a concurrent render is discarded, `open === false` or the next committed `useLayoutEffect`
  // overwrites/clears the ref cleanly.
  if (open && !committedOpenRef.current && typeof document !== 'undefined') {
    if (preOpenActiveRef.current === null) {
      preOpenActiveRef.current = document.activeElement;
    }
  } else if (!open) {
    committedOpenRef.current = false;
    preOpenActiveRef.current = null;
  }

  useLayoutEffect(() => {
    if (!open || typeof document === 'undefined') {
      committedOpenRef.current = false;
      preOpenActiveRef.current = null;
      interruptedInsideRef.current = null;
      return;
    }
    committedOpenRef.current = true;
    const surface = surfaceRef.current;
    const active = document.activeElement;
    const explicit = explicitRef.current;
    returnRef.current =
      explicit ??
      pickReturnTarget(active, surface) ??
      pickReturnTarget(preOpenActiveRef.current, surface);

    // Under React StrictMode's simulated unmount -> remount of initial effects, put focus back on
    // the autoFocused element inside `surface` that the simulated cleanup just blurred.
    const interrupted = interruptedInsideRef.current;
    interruptedInsideRef.current = null;
    if (
      interrupted &&
      interrupted.isConnected &&
      surface !== null &&
      surface.contains(interrupted) &&
      (isBlankFocus(document.activeElement) || document.activeElement === returnRef.current)
    ) {
      interrupted.focus();
    }

    return () => {
      const target = returnRef.current;
      returnRef.current = null;
      if (!target || !target.isConnected) return;
      const current = document.activeElement;
      const insideSurface =
        surface !== null && current instanceof HTMLElement && surface.contains(current);
      if (insideSurface) {
        interruptedInsideRef.current = current;
      }
      // `surface` was captured at open: after unmount `surfaceRef.current` is already null.
      if (
        isBlankFocus(current) ||
        insideSurface ||
        (current instanceof HTMLElement && !current.isConnected)
      ) {
        restoreFocusToTarget(target);
      }
    };
  }, [open, surfaceRef]);
}
