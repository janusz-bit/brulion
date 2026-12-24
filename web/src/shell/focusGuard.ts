import { useAppStore } from '@/store/appStore';
import { hasBlockingOverlay } from './overlayStack';

/**
 * The rule of the keyboard: a key goes to the field that has the focus, or nowhere. Losing a key
 * in a rare moment is acceptable; a key in the wrong place, a command run by mistake or a
 * password in a note is not.
 *
 * So code that gives a field the focus *later* — when a view has loaded, the shell has answered,
 * a frame has passed — asks here at the moment it does so, and gives the focus up for good when
 * the answer is no: the person may have locked the app, opened a window or gone to another field
 * meanwhile. (Whoever does not ask still cannot take the keyboard from the lock screen, which
 * holds it itself: `LockScreenOverlay`.)
 */

/** Whether `el` takes typed text: a field (a password too), a `<select>`, a `contenteditable`. */
function isEditable(el: Element): boolean {
  if (el instanceof HTMLTextAreaElement || el instanceof HTMLSelectElement) return true;
  if (el instanceof HTMLInputElement) {
    return !/^(button|submit|reset|checkbox|radio|range|color|file|image)$/i.test(el.type);
  }
  return (
    (el instanceof HTMLElement && el.isContentEditable) ||
    /^(textbox|combobox|searchbox|spinbutton)$/.test(el.getAttribute('role') ?? '')
  );
}

/**
 * Whether `target` may take the keyboard now. No while the app is locked or the window hidden,
 * while the view it is in is `inert`, while a window over the page is open that `target` is not
 * in, and while the focus is in an iframe or in an editable field of another view
 * (`[data-focus-scope]`).
 */
export function mayTakeFocus(target: Element): boolean {
  if (useAppStore.getState().lockStatus.locked || document.visibilityState === 'hidden') return false;
  if (target.closest('[inert]')) return false;
  // (A dialog that does not say it is modal is a popover: the page under it stays usable.)
  const windows = Array.from(document.querySelectorAll('[aria-modal="true"], dialog[open]'));
  if (!windows.some((el) => el.contains(target)) && (windows.length > 0 || hasBlockingOverlay())) {
    return false;
  }
  const active = document.activeElement;
  if (!active || active === target) return true;
  if (active instanceof HTMLIFrameElement) return false;
  if (!isEditable(active)) return true;
  return Array.from(document.querySelectorAll('[data-focus-scope]')).some(
    (view) => view.contains(target) && view.contains(active),
  );
}

/** Gives `el` the focus if it may take it now (`mayTakeFocus`); says whether it did. */
export function focusIfAllowed(el: HTMLElement | null | undefined): boolean {
  if (!el || !mayTakeFocus(el)) return false;
  el.focus();
  return true;
}
