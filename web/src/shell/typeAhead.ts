/**
 * Keys typed after a shortcut that is taking the keyboard somewhere that is not ready yet.
 *
 * `Ctrl+J` from another screen opens today's journal, which mounts, loads and opens its
 * add-a-block field a few frames later. A key pressed in between would go to the page's body and
 * be lost, and the first letters of a note typed at once are the ones people notice. While the
 * buffer is armed it holds the printable keys (and Backspace over them) and hands them to the
 * first editable field that takes the focus where the shortcut pointed (`accepts`), as if the
 * field had been there from the start. Anything else — a chord, Enter, Esc, Tab, an arrow, a
 * click, an IME composition — gives the keys back to the page and ends the wait.
 */

interface Armed {
  /** What was typed so far. */
  text: string;
  /** Printable keys are still held back; false once another key ended the wait. */
  collecting: boolean;
  /** The element the keys are for: the first editable field inside it that takes the focus. */
  accepts: (el: Element) => boolean;
  /** Called when the keys have been given to a field. */
  onLanded: (() => void) | undefined;
  timer: number;
}

let armed: Armed | null = null;

/** How long a shortcut's keys are held back while its destination is not ready. */
export const TYPE_AHEAD_TTL_MS = 5_000;

function isTextField(el: Element | null): el is HTMLTextAreaElement | HTMLInputElement {
  if (el instanceof HTMLTextAreaElement) return !el.readOnly && !el.disabled;
  if (el instanceof HTMLInputElement) {
    return (
      !el.readOnly &&
      !el.disabled &&
      ['text', 'search', 'url', 'tel', 'email', ''].includes(el.type.toLowerCase())
    );
  }
  return false;
}

function isPrintable(event: KeyboardEvent): boolean {
  if (event.isComposing || event.key === 'Dead' || event.key === 'Process') return false;
  if (Array.from(event.key).length !== 1) return false;
  const altGraph = event.getModifierState?.('AltGraph') === true;
  if (event.metaKey) return false;
  // AltGr (Polish `ą`, `ł`, …) reports Ctrl+Alt on Windows; any other chord is a shortcut.
  if ((event.ctrlKey || event.altKey) && !altGraph) return false;
  return true;
}

function onKeyDown(event: KeyboardEvent) {
  const state = armed;
  if (!state?.collecting || event.defaultPrevented) return;
  if (event.key === 'Shift' || event.key === 'CapsLock' || event.key === 'AltGraph') return;
  if (isPrintable(event)) {
    event.preventDefault();
    event.stopImmediatePropagation();
    state.text += event.key;
    return;
  }
  if (event.key === 'Backspace' && state.text.length > 0) {
    event.preventDefault();
    event.stopImmediatePropagation();
    state.text = Array.from(state.text).slice(0, -1).join('');
    return;
  }
  // The key is the page's: the keys held so far stay for the field, the wait for more ends.
  state.collecting = false;
}

function onFocusIn(event: FocusEvent) {
  const state = armed;
  const target = event.target;
  if (!state || !(target instanceof Element)) return;
  if (!isTextField(target) || !state.accepts(target)) return;
  // After the code that moved the focus is done, before the next key.
  queueMicrotask(() => {
    if (armed === state && document.activeElement === target) deliverTypeAhead(target);
  });
}

function onPointerDown() {
  disarmTypeAhead();
}

/**
 * Starts holding back the printable keys. Does nothing, and returns false, when a field the
 * shortcut points at (`accepts`) already has the focus: its keys are already going where they
 * belong.
 */
export function armTypeAhead(accepts: (el: Element) => boolean, onLanded?: () => void): boolean {
  const active = document.activeElement;
  if (active && isTextField(active) && accepts(active)) {
    disarmTypeAhead();
    return false;
  }
  if (armed) {
    // Asked again while waiting (a flow that asks before and after a step): what was typed so
    // far stays, and the wait starts anew.
    window.clearTimeout(armed.timer);
    armed.timer = window.setTimeout(disarmTypeAhead, TYPE_AHEAD_TTL_MS);
    armed.accepts = accepts;
    armed.onLanded = onLanded;
    return true;
  }
  armed = {
    text: '',
    collecting: true,
    accepts,
    onLanded,
    timer: window.setTimeout(disarmTypeAhead, TYPE_AHEAD_TTL_MS),
  };
  window.addEventListener('keydown', onKeyDown, true);
  document.addEventListener('focusin', onFocusIn, true);
  window.addEventListener('pointerdown', onPointerDown, true);
  return true;
}

/** Gives up: the keys held back are dropped and the page hears keys as usual. */
export function disarmTypeAhead(): void {
  if (!armed) return;
  window.clearTimeout(armed.timer);
  armed = null;
  window.removeEventListener('keydown', onKeyDown, true);
  document.removeEventListener('focusin', onFocusIn, true);
  window.removeEventListener('pointerdown', onPointerDown, true);
}

/** True while keys are being held back for a destination that is not ready. */
export function typeAheadArmed(): boolean {
  return armed !== null;
}

/**
 * Puts the keys held back into `field` at its caret (over its selection) as the page's own
 * typing would: the field's `input` event fires, so a controlled React field takes it. Ends the
 * wait. Without keys held back it only ends the wait.
 */
export function deliverTypeAhead(field: HTMLTextAreaElement | HTMLInputElement): void {
  const state = armed;
  disarmTypeAhead();
  state?.onLanded?.();
  if (!state || state.text.length === 0) return;
  const start = field.selectionStart ?? field.value.length;
  const end = field.selectionEnd ?? start;
  const next = `${field.value.slice(0, start)}${state.text}${field.value.slice(end)}`;
  // The setter of the prototype, past the one React puts on the node to track its value.
  const proto = field instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
  Object.getOwnPropertyDescriptor(proto, 'value')?.set?.call(field, next);
  const caret = start + state.text.length;
  field.setSelectionRange(caret, caret);
  field.dispatchEvent(
    new InputEvent('input', { bubbles: true, inputType: 'insertText', data: state.text }),
  );
}
