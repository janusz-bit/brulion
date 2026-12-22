/**
 * Keys typed while the place they are for is not there yet.
 *
 * `Ctrl+J` from another screen opens today's journal, which mounts, loads and opens its
 * add-a-block field a few frames later; a block paste is answered by the shell a few frames
 * later. A key pressed in between would go to the page's body (or into the text that is about to
 * be replaced) and be lost, and the first letters typed are the ones people notice. While the
 * buffer is armed it holds the printable keys (and Backspace over them) and hands them to the
 * first editable field that takes the focus where they were meant to go (`accepts`), as if the
 * field had been there from the start.
 *
 * What is held is text the person typed for one place and nobody else may see, so it is held
 * only while that place is the only thing that has the person's attention:
 *
 * - `isSafe` (asked at every key and before the keys are handed over) says whether anything else
 *   has taken the keyboard — App Lock, a dialog, an overlay, a field outside the destination. If
 *   it does not hold, everything held is dropped and the wait ends, and the key goes where the
 *   page sent it. Callers say what "anything else" is; a window of a kind nobody has thought of
 *   yet is a dialog, a field or an overlay and is covered by the caller's checks;
 * - any other key (a chord, Enter, Esc, Tab, an arrow), a click, a lock or a change of view or
 *   notebook (`watch`) drops what is held and ends the wait. A caller that asks again within the
 *   same event (a second `Ctrl+J`) keeps the wait and what is held;
 * - the wait ends by itself after `TYPE_AHEAD_TTL_MS`.
 *
 * Bare modifier keys (Control and Alt before the AltGr letter on Windows, Option on macOS) are no
 * keys: they neither end the wait nor go into the text.
 */

interface Armed {
  /** What was typed so far. */
  text: string;
  /** Printable keys are still held back. */
  collecting: boolean;
  /** The element the keys are for: the first editable field inside it that takes the focus. */
  accepts: (el: Element) => boolean;
  /** Whether the keyboard is still the destination's alone. */
  isSafe: () => boolean;
  /** Keys that are no text keep what is held and only stop the collecting (default: drop it). */
  keepOnOtherKeys: boolean;
  /** Called when the keys have been given to a field. */
  onLanded: (() => void) | undefined;
  /** Undoes the caller's `watch`. */
  unwatch: (() => void) | undefined;
  timer: number;
  /** A key ended the wait, unless the caller asks again before the event is over. */
  endingBy: number | null;
  /** What was held when that key came: given back if the caller asks again at once. */
  stash: string;
}

let armed: Armed | null = null;

/** How long keys are held back while their destination is not ready. */
export const TYPE_AHEAD_TTL_MS = 5_000;

export interface ArmOptions {
  /** Whether the keyboard is still the destination's alone; checked at every key. */
  isSafe?: () => boolean;
  /** Called when the keys have been given to a field. */
  onLanded?: () => void;
  /**
   * Starts watching what else could take the keyboard (the store's lock, view, notebook) and
   * returns what stops it; the callback ends the wait and drops what is held.
   */
  watch?: (end: () => void) => () => void;
  /** An Enter, an arrow… keeps what was held (a paste's answer is awaited, nothing else). */
  keepOnOtherKeys?: boolean;
}

const BARE_MODIFIERS = new Set([
  'Shift',
  'Control',
  'Alt',
  'AltGraph',
  'Meta',
  'OS',
  'Super',
  'Hyper',
  'CapsLock',
  'NumLock',
  'ScrollLock',
  'Fn',
  'FnLock',
  'Symbol',
  'SymbolLock',
]);

/** A text field the person can type into (not a button-like input). */
export function isTextField(el: Element | null): el is HTMLTextAreaElement | HTMLInputElement {
  if (el instanceof HTMLTextAreaElement) return !el.readOnly && !el.disabled;
  if (el instanceof HTMLInputElement) {
    return (
      !el.readOnly &&
      !el.disabled &&
      !['button', 'submit', 'reset', 'checkbox', 'radio', 'range', 'color', 'file', 'image'].includes(
        el.type.toLowerCase(),
      )
    );
  }
  return false;
}

/**
 * Whether `el` takes typed text: a field, a `<select>`, a `contenteditable` or an ARIA text
 * role. Passwords are fields.
 */
export function isEditableElement(el: Element | null): boolean {
  if (!el) return false;
  if (isTextField(el) || el instanceof HTMLSelectElement) return true;
  if (el instanceof HTMLElement && el.isContentEditable) return true;
  const role = el.getAttribute('role');
  return role === 'textbox' || role === 'combobox' || role === 'searchbox' || role === 'spinbutton';
}

const isAscii = (key: string) => (key.codePointAt(0) ?? 0) < 128;

/**
 * Whether the keydown is a character typed (as opposed to a shortcut): the key is one character,
 * and either no Control/Alt/Meta is down, or the modifiers are only how the layout reaches the
 * character:
 *   - Linux and macOS: Alt (Option) with a character beyond ASCII (`ą`, `ż`, `ł` …);
 *   - Windows: AltGr is Control+Alt, and it gives a character beyond ASCII, or the system says
 *     AltGraph is down (`getModifierState`), which an ASCII character such as `@` needs.
 * Control or Alt with a plain ASCII character is a shortcut; Meta always is.
 */
export function isTypedCharacter(event: KeyboardEvent): boolean {
  if (event.isComposing || event.key === 'Dead' || event.key === 'Process') return false;
  if (Array.from(event.key).length !== 1) return false;
  if (event.metaKey) return false;
  const altGraph = event.getModifierState?.('AltGraph') === true;
  if (!event.ctrlKey && !event.altKey) return true;
  if (altGraph) return true;
  return !isAscii(event.key);
}

/** Drops what is held and gives the keyboard back. */
export function disarmTypeAhead(): void {
  const state = armed;
  if (!state) return;
  armed = null;
  window.clearTimeout(state.timer);
  state.unwatch?.();
  window.removeEventListener('keydown', onKeyDown, true);
  window.removeEventListener('compositionend', onCompositionEnd, true);
  document.removeEventListener('focusin', onFocusIn, true);
  window.removeEventListener('pointerdown', onPointerDown, true);
}

function onKeyDown(event: KeyboardEvent) {
  const state = armed;
  if (!state || event.defaultPrevented) return;
  // Something else has the keyboard (a lock, a dialog, a field elsewhere): nothing is held, what
  // was held is dropped, and the key goes where the page sent it.
  if (!state.isSafe()) {
    disarmTypeAhead();
    return;
  }
  if (!state.collecting) return;
  // A bare modifier is no key (AltGr on Windows is Control, then Alt, then the letter).
  if (BARE_MODIFIERS.has(event.key)) return;
  // A dead key or an IME's key is a stage of a composed character: `compositionend` (or the
  // character's own keydown) brings the result.
  if (event.key === 'Dead' || event.key === 'Process' || event.isComposing) return;
  if (isTypedCharacter(event)) {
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
  // Any other key — a chord, Enter, Esc, Tab, an arrow — is the person doing something else. The
  // wait ends after the event, unless the caller asks again within it (a second `Ctrl+J`).
  state.collecting = false;
  if (state.keepOnOtherKeys) return;
  // What is held is out of reach from now on (a field that takes the focus before the wait is
  // over gets nothing), and comes back only if the caller asks again within the event.
  state.stash = state.text;
  state.text = '';
  state.endingBy = window.setTimeout(() => {
    if (armed === state && state.endingBy !== null) disarmTypeAhead();
  }, 0);
}

function onCompositionEnd(event: CompositionEvent) {
  const state = armed;
  if (!state?.collecting || !state.isSafe()) return;
  if (isEditableElement(event.target instanceof Element ? event.target : null)) return;
  if (event.data) state.text += event.data;
}

function onFocusIn(event: FocusEvent) {
  const state = armed;
  const target = event.target;
  if (!state || !(target instanceof Element)) return;
  if (!isEditableElement(target)) return;
  if (!state.accepts(target)) {
    // A field elsewhere took the focus: it is not where the keys were going.
    if (!state.keepOnOtherKeys) disarmTypeAhead();
    return;
  }
  if (!isTextField(target)) return;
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
 * keys are for (`accepts`) already has the focus (they are going where they belong), or when
 * `isSafe` does not hold. Asked again while waiting, it keeps what was typed and starts the wait
 * anew.
 */
export function armTypeAhead(accepts: (el: Element) => boolean, options: ArmOptions = {}): boolean {
  const isSafe = options.isSafe ?? (() => true);
  const active = document.activeElement;
  if (active && isTextField(active) && accepts(active)) {
    disarmTypeAhead();
    return false;
  }
  if (!isSafe()) {
    disarmTypeAhead();
    return false;
  }
  if (armed) {
    const state = armed;
    window.clearTimeout(state.timer);
    state.timer = window.setTimeout(disarmTypeAhead, TYPE_AHEAD_TTL_MS);
    state.accepts = accepts;
    state.isSafe = isSafe;
    state.onLanded = options.onLanded;
    // The key that seemed to end the wait was the request itself.
    if (state.endingBy !== null) {
      window.clearTimeout(state.endingBy);
      state.endingBy = null;
      state.collecting = true;
      state.text = state.stash;
      state.stash = '';
    }
    return true;
  }
  const state: Armed = {
    text: '',
    collecting: true,
    accepts,
    isSafe,
    keepOnOtherKeys: options.keepOnOtherKeys === true,
    onLanded: options.onLanded,
    unwatch: undefined,
    timer: window.setTimeout(disarmTypeAhead, TYPE_AHEAD_TTL_MS),
    endingBy: null,
    stash: '',
  };
  armed = state;
  state.unwatch = options.watch?.(disarmTypeAhead);
  window.addEventListener('keydown', onKeyDown, true);
  window.addEventListener('compositionend', onCompositionEnd, true);
  document.addEventListener('focusin', onFocusIn, true);
  window.addEventListener('pointerdown', onPointerDown, true);
  return true;
}

/** True while keys are being held back for a destination that is not ready. */
export function typeAheadArmed(): boolean {
  return armed !== null;
}

/** What is held now (for tests and for callers that insert it themselves). */
export function heldTypeAhead(): string {
  return armed?.text ?? '';
}

/** Takes what is held and ends the wait (for a caller that puts it in itself). */
export function takeTypeAhead(): string {
  const text = armed?.text ?? '';
  disarmTypeAhead();
  return text;
}

/**
 * Puts `text` into `field` at its caret (over its selection) as the page's own typing would: the
 * field's `input` event fires, so a controlled React field takes it.
 */
export function insertTextAtCaret(field: HTMLTextAreaElement | HTMLInputElement, text: string): void {
  if (text.length === 0) return;
  const start = field.selectionStart ?? field.value.length;
  const end = field.selectionEnd ?? start;
  const next = `${field.value.slice(0, start)}${text}${field.value.slice(end)}`;
  // The setter of the prototype, past the one React puts on the node to track its value.
  const proto =
    field instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
  Object.getOwnPropertyDescriptor(proto, 'value')?.set?.call(field, next);
  const caret = start + text.length;
  field.setSelectionRange(caret, caret);
  field.dispatchEvent(
    new InputEvent('input', { bubbles: true, inputType: 'insertText', data: text }),
  );
}

/**
 * Puts the keys held back into `field` and ends the wait. Nothing is handed over when `isSafe`
 * no longer holds: it is dropped. Without keys held back it only ends the wait.
 */
export function deliverTypeAhead(field: HTMLTextAreaElement | HTMLInputElement): void {
  const state = armed;
  const safe = state ? state.isSafe() : true;
  disarmTypeAhead();
  state?.onLanded?.();
  if (!state || !safe || state.text.length === 0) return;
  insertTextAtCaret(field, state.text);
}
