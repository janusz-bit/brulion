import { useAppStore } from '@/store/appStore';
import { hasBlockingOverlay } from './overlayStack';
import { isEditableElement } from './typeAhead';

/** What a window of any kind says about itself (an overlay that did not register is found too). */
const OPEN_WINDOW_SELECTOR = '[role="dialog"],[role="alertdialog"],[aria-modal="true"],dialog[open]';

/**
 * Whether the keyboard is still the destination's alone, the only time keys typed ahead are held
 * (`typeAhead.ts`): App Lock is not up, no dialog or overlay is open, and no field outside the
 * destination (`isDestination`) has the focus — a password, a search field. `ownWindow`: a
 * selector for the caller's own window, which asks while it is still on the screen (the setup
 * asks to open today's journal) and is no reason to give up while it is there.
 *
 * Asked at every key and before anything is handed over, and made of what the page shows rather
 * than of a list of windows: a window of a kind nobody has thought of yet is a dialog, an
 * overlay or a field, and is covered.
 */
export function keysAreSafe(
  isDestination: (el: Element) => boolean,
  options: { ownWindow?: string } = {},
): boolean {
  if (useAppStore.getState().lockStatus.locked) return false;
  const own = options.ownWindow ? document.querySelector(options.ownWindow) : null;
  const otherDialog = Array.from(document.querySelectorAll(OPEN_WINDOW_SELECTOR)).some(
    (el) => !own || !(el === own || own.contains(el)),
  );
  // (The overlay stack holds the own window's entry too, until it is gone from the page.)
  if (otherDialog || (!own && hasBlockingOverlay())) return false;
  const active = document.activeElement;
  if (active && active !== document.body && isEditableElement(active) && !isDestination(active)) {
    return false;
  }
  return true;
}
