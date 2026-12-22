import { useAppStore } from '@/store/appStore';
import { hasBlockingOverlay } from './overlayStack';

/**
 * The rule of the keyboard: a key goes to the field that has the focus, or nowhere. Losing a key
 * in a rare moment is acceptable; a key in the wrong place, a command run by mistake or a
 * password in a note is not.
 *
 * So a field that takes the focus *later* — after a frame, after the shell answered, when a view
 * has loaded — asks `mayTakeFocus` at the moment it does so, and does nothing when the answer is
 * no. The person may have locked the app, opened a window or gone to another field meanwhile.
 */

/** What a window of any kind says about itself (an overlay that did not register is found too). */
const OPEN_WINDOW_SELECTOR = '[role="dialog"],[role="alertdialog"],[aria-modal="true"],dialog[open]';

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
 * Whether `el` takes typed text: a field (a password too), a `<select>`, a `contenteditable` or
 * an ARIA text role.
 */
export function isEditableElement(el: Element | null): boolean {
  if (!el) return false;
  if (isTextField(el) || el instanceof HTMLSelectElement) return true;
  if (el instanceof HTMLElement && el.isContentEditable) return true;
  const role = el.getAttribute('role');
  return role === 'textbox' || role === 'combobox' || role === 'searchbox' || role === 'spinbutton';
}

/** The outermost `[data-focus-scope]` around `el`: the view a field belongs to. */
function focusScope(el: Element): Element | null {
  let scope: Element | null = null;
  let node = el.closest('[data-focus-scope]');
  while (node) {
    scope = node;
    node = node.parentElement?.closest('[data-focus-scope]') ?? null;
  }
  return scope;
}

export interface MayTakeFocusOptions {
  /** What had the focus when the person asked (a shortcut pressed in a search field): no reason to give up. */
  from?: Element | null;
  /**
   * Only the window checks (the lock, an overlay, a hidden window): for a caret the person moves
   * with their own keys, whose field may be a popover's or the page title's.
   */
  windowOnly?: boolean;
}

/**
 * Whether `target` may take the keyboard now. No when:
 * - App Lock is up (unless `target` is the lock's own);
 * - the window is hidden;
 * - a blocking overlay or a dialog is open that `target` is not part of;
 * - unless `windowOnly`: the focus is in an iframe (a web viewer, an embed), or in an editable
 *   field (a password, a search, the terminal's) that is neither `target`, nor `from`, nor in the
 *   same view (`[data-focus-scope]`) as `target`.
 */
export function mayTakeFocus(target: Element, options: MayTakeFocusOptions = {}): boolean {
  if (typeof document === 'undefined') return false;
  if (useAppStore.getState().lockStatus.locked) {
    return target.closest('[data-testid="lock-screen-overlay"]') !== null;
  }
  if (document.visibilityState === 'hidden') return false;
  const windows = Array.from(document.querySelectorAll(OPEN_WINDOW_SELECTOR)).filter(
    (w) => w.closest('[hidden]') === null,
  );
  // A window is open over the page: only its own fields may take the keyboard.
  const inWindow = windows.some((w) => w.contains(target));
  if (!inWindow && (windows.length > 0 || hasBlockingOverlay())) return false;
  if (options.windowOnly) return true;
  const active = document.activeElement;
  if (!active || active === document.body || active === target || active === options.from) return true;
  if (active instanceof HTMLIFrameElement) return false;
  if (!isEditableElement(active)) return true;
  const scope = focusScope(target);
  return scope !== null && scope.contains(active);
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

/** A modifier pressed on its own (Control and Alt before AltGr's letter on Windows): no key. */
export function isBareModifier(key: string): boolean {
  return BARE_MODIFIERS.has(key);
}

/** The parts of a keydown `isTypedCharacter` reads (a queued key keeps them). */
export interface TypedKeyFacts {
  key: string;
  ctrlKey: boolean;
  altKey: boolean;
  metaKey: boolean;
  isComposing: boolean;
  /** `getModifierState('AltGraph')`. */
  altGraph: boolean;
}

/** The facts of a keydown, for `isTypedCharacter`. */
export function typedKeyFacts(event: KeyboardEvent): TypedKeyFacts {
  return {
    key: event.key,
    ctrlKey: event.ctrlKey,
    altKey: event.altKey,
    metaKey: event.metaKey,
    isComposing: event.isComposing,
    altGraph: event.getModifierState?.('AltGraph') === true,
  };
}

/**
 * Whether a keydown is a character typed (as opposed to a shortcut): the key is one character,
 * and either no Control/Alt/Meta is down, or the modifiers are only how the layout reaches the
 * character:
 *   - Linux and macOS: Alt (Option) with a character beyond ASCII (`ą`, `ż`, `ł` …);
 *   - Windows: AltGr is Control+Alt, giving a character beyond ASCII, or the system says AltGraph
 *     is down, which an ASCII character needs (`@` and `{` on Polish and German layouts).
 * Control or Alt with a plain ASCII character is a shortcut; Meta always is. A dead key, an IME's
 * `Process` and a key inside a composition are no characters yet.
 */
export function isTypedCharacter(event: TypedKeyFacts | KeyboardEvent): boolean {
  const facts = 'altGraph' in event ? event : typedKeyFacts(event);
  if (facts.isComposing || facts.key === 'Dead' || facts.key === 'Process') return false;
  if (Array.from(facts.key).length !== 1) return false;
  if (facts.metaKey) return false;
  if (!facts.ctrlKey && !facts.altKey) return true;
  if (facts.altGraph) return true;
  return (facts.key.codePointAt(0) ?? 0) > 127;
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
  field.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText', data: text }));
}

/** Focuses `el` if `mayTakeFocus` allows it now; says whether it did. */
export function focusIfAllowed(el: HTMLElement | null | undefined, options?: MayTakeFocusOptions): boolean {
  if (!el || !mayTakeFocus(el, options)) return false;
  el.focus();
  return true;
}
