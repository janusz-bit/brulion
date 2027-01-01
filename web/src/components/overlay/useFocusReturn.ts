import { useLayoutEffect, useRef, type RefObject } from 'react';
import { mayTakeFocus } from '@/shell/focusGuard';

/**
 * Where an overlay that opens while nothing has the focus was opened from: what the pointer pressed
 * last (a key pressed since then forgets it), or what an overlay that has just closed could not give
 * the focus back to (the notebook switcher opens the start screen, which makes the page under it
 * inert before the switcher is gone).
 */
let openedFrom: WeakRef<Element> | null = null;

if (typeof window !== 'undefined') {
  const onPress = (event: Event) => {
    openedFrom = event.target instanceof Element ? new WeakRef(event.target) : null;
  };
  window.addEventListener('pointerdown', onPress, true);
  window.addEventListener('contextmenu', onPress, true);
  window.addEventListener(
    'keydown',
    () => {
      openedFrom = null;
    },
    true,
  );
}

function isBlankFocus(el: Element | null): boolean {
  return el === null || el === document.body || el === document.documentElement;
}

function pickReturnTarget(
  candidate: Element | null,
  surface: HTMLElement | null,
): Element | null {
  return candidate?.isConnected &&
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

/**
 * Focuses the first control of the block row that can take the focus, in selector-priority order:
 * for a target that is gone or hides as its menu closes (the row's editor, a hover-revealed
 * `.block-actions-btn`) and for a press on the row's text, which cannot take the focus itself. A row
 * without one (a heading on a phone has no bullet) takes it itself, until it loses it.
 */
function focusRow(row: HTMLElement | null, except: Element | null): boolean {
  if (!row?.isConnected) return false;
  for (const selector of FALLBACK_ROW_SELECTORS) {
    for (const el of row.querySelectorAll<HTMLElement>(selector)) {
      if (el === except) continue;
      el.focus({ preventScroll: true });
      if (document.activeElement === el) return true;
    }
  }
  row.setAttribute('tabindex', '-1');
  row.focus({ preventScroll: true });
  if (document.activeElement !== row) {
    row.removeAttribute('tabindex');
    return false;
  }
  row.addEventListener('blur', () => row.removeAttribute('tabindex'), { once: true });
  return true;
}

const FOCUSABLE_ANCESTOR = 'button, a[href], input, textarea, select, [tabindex]';

/** What was pressed may be the icon of a button: the control it belongs to comes first. */
function restoreFocusToTarget(target: Element, row: HTMLElement | null): boolean {
  const control = target.isConnected ? target.closest<HTMLElement>(FOCUSABLE_ANCESTOR) : null;
  if (control && (control === target || !row || row.contains(control))) {
    control.focus();
    if (document.activeElement === control) return true;
    // A hover/focus-revealed control (e.g. `.block-actions-btn`, hidden via `visibility: hidden`
    // at rest so desktop rows avoid per-block WebKit RenderLayers) cannot take focus while hidden,
    // even though `:focus` / `:focus-within` keeps it visible once focused. Reveal briefly only if
    // its focused CSS state keeps it visible after removing the inline override.
    if (typeof window !== 'undefined' && window.getComputedStyle(control).visibility === 'hidden') {
      const prevVisibility = control.style.visibility;
      control.style.visibility = 'visible';
      control.focus();
      control.style.visibility = prevVisibility;
      if (
        document.activeElement === control &&
        window.getComputedStyle(control).visibility !== 'hidden'
      ) {
        return true;
      }
      if (document.activeElement === control) {
        control.blur();
      }
    }
  }
  return focusRow(row, target);
}

/**
 * Remembers where the focus was when an overlay opened and gives it back when the overlay closes
 * (or unmounts): to `returnFocusTo` when given (the right-clicked row of a context menu), else to
 * the element focused at open, else (nothing had the focus, or the press took it away) to where it
 * was opened from (`openedFrom`). A target that cannot take the focus or is gone by then (a block's
 * editor closes as its menu takes the focus) hands it to its block row's first control. The focus is
 * given back only while it is inside the overlay or nowhere (`body`) — a user who clicked elsewhere
 * keeps their new focus, and a trigger that was unmounted with its row is not refocused.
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
  const returnRef = useRef<Element | null>(null);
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
      pickReturnTarget(preOpenActiveRef.current, surface) ??
      pickReturnTarget(openedFrom?.deref() ?? null, surface);
    const row = returnRef.current?.closest<HTMLElement>('.block-row') ?? null;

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
      if (!target) return;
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
        if (!restoreFocusToTarget(target, row)) {
          const place = target.isConnected ? target : row;
          openedFrom = place?.isConnected ? new WeakRef(place) : null;
          // The page may still be inert under a full-screen overlay: React takes the overlay out
          // before it changes the elements that stay.
          queueMicrotask(() => {
            if (place && isBlankFocus(document.activeElement) && mayTakeFocus(place)) {
              restoreFocusToTarget(target, row);
            }
          });
        }
      }
    };
  }, [open, surfaceRef]);
}
