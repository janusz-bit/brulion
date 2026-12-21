/**
 * Input for the remote control's DOM bridge (docs/CLI.md "Remote control"): the pointer gestures,
 * key strokes and typing that `brulion-cli app click | type | key | scroll | drag …` ask for,
 * played as DOM events on the page.
 *
 * The events are made by script (`isTrusted` is false), so the browser does not act on them by
 * itself: what a real key or button would do next — put a character into a field, move the caret,
 * move the focus with Tab, press a button with Space — is done here, after the page's own
 * handlers had their say and only when none of them called `preventDefault()`.
 */

export type PointerDevice = 'mouse' | 'touch';
export type PointerButton = 'left' | 'right' | 'middle';

export interface Modifiers {
  ctrl: boolean;
  shift: boolean;
  alt: boolean;
  meta: boolean;
}

export const NO_MODIFIERS: Modifiers = { ctrl: false, shift: false, alt: false, meta: false };

export interface Point {
  x: number;
  y: number;
}

/** How long the steps of a gesture take, in milliseconds (tests shorten them). */
export const inputTimings = {
  /** Between pressing and releasing a button or finger. */
  press: 60,
  /** Between the two clicks of a double click. */
  betweenClicks: 80,
  /** Between the steps of a drag. */
  dragStep: 16,
  /** How many moves a drag is made of. */
  dragSteps: 12,
  /** After this many typed keys the page gets a turn to draw and to answer. */
  typeBatch: 24,
};

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => window.setTimeout(resolve, ms));
}

let viewAccepted: boolean | null = null;

/**
 * The window an event is seen from (`UIEvent.view`), as a real one names it — left out where the
 * DOM refuses its own window there (the one tests run in).
 */
function eventView(): { view?: Window } {
  if (viewAccepted === null) {
    try {
      void new UIEvent('probe', { view: window });
      viewAccepted = true;
    } catch {
      viewAccepted = false;
    }
  }
  return viewAccepted ? { view: window } : {};
}

// ---- Keys ---------------------------------------------------------------------------------------

export interface KeyStroke {
  /** `KeyboardEvent.key`. */
  key: string;
  /** `KeyboardEvent.code` ("" when unknown). */
  code: string;
  /** The legacy `keyCode` / `which`. */
  keyCode: number;
  modifiers: Modifiers;
}

interface NamedKey {
  key: string;
  code: string;
  keyCode: number;
}

const NAMED_KEYS: Record<string, NamedKey> = {
  return: { key: 'Enter', code: 'Enter', keyCode: 13 },
  enter: { key: 'Enter', code: 'Enter', keyCode: 13 },
  esc: { key: 'Escape', code: 'Escape', keyCode: 27 },
  escape: { key: 'Escape', code: 'Escape', keyCode: 27 },
  tab: { key: 'Tab', code: 'Tab', keyCode: 9 },
  backspace: { key: 'Backspace', code: 'Backspace', keyCode: 8 },
  del: { key: 'Delete', code: 'Delete', keyCode: 46 },
  delete: { key: 'Delete', code: 'Delete', keyCode: 46 },
  ins: { key: 'Insert', code: 'Insert', keyCode: 45 },
  insert: { key: 'Insert', code: 'Insert', keyCode: 45 },
  home: { key: 'Home', code: 'Home', keyCode: 36 },
  end: { key: 'End', code: 'End', keyCode: 35 },
  pgup: { key: 'PageUp', code: 'PageUp', keyCode: 33 },
  pageup: { key: 'PageUp', code: 'PageUp', keyCode: 33 },
  pgdown: { key: 'PageDown', code: 'PageDown', keyCode: 34 },
  pagedown: { key: 'PageDown', code: 'PageDown', keyCode: 34 },
  left: { key: 'ArrowLeft', code: 'ArrowLeft', keyCode: 37 },
  arrowleft: { key: 'ArrowLeft', code: 'ArrowLeft', keyCode: 37 },
  up: { key: 'ArrowUp', code: 'ArrowUp', keyCode: 38 },
  arrowup: { key: 'ArrowUp', code: 'ArrowUp', keyCode: 38 },
  right: { key: 'ArrowRight', code: 'ArrowRight', keyCode: 39 },
  arrowright: { key: 'ArrowRight', code: 'ArrowRight', keyCode: 39 },
  down: { key: 'ArrowDown', code: 'ArrowDown', keyCode: 40 },
  arrowdown: { key: 'ArrowDown', code: 'ArrowDown', keyCode: 40 },
  space: { key: ' ', code: 'Space', keyCode: 32 },
  plus: { key: '+', code: 'Equal', keyCode: 187 },
  minus: { key: '-', code: 'Minus', keyCode: 189 },
  comma: { key: ',', code: 'Comma', keyCode: 188 },
  period: { key: '.', code: 'Period', keyCode: 190 },
  slash: { key: '/', code: 'Slash', keyCode: 191 },
  backslash: { key: '\\', code: 'Backslash', keyCode: 220 },
  semicolon: { key: ';', code: 'Semicolon', keyCode: 186 },
  menu: { key: 'ContextMenu', code: 'ContextMenu', keyCode: 93 },
};

for (let n = 1; n <= 12; n += 1) {
  NAMED_KEYS[`f${n}`] = { key: `F${n}`, code: `F${n}`, keyCode: 111 + n };
}

const MODIFIER_NAMES: Record<string, keyof Modifiers> = {
  ctrl: 'ctrl',
  control: 'ctrl',
  shift: 'shift',
  alt: 'alt',
  option: 'alt',
  meta: 'meta',
  cmd: 'meta',
  command: 'meta',
  super: 'meta',
  win: 'meta',
};

/** `KeyboardEvent.code` and `keyCode` of a typed character, as far as a US keyboard has them. */
function physicalKey(ch: string): { code: string; keyCode: number } {
  if (/^[a-zA-Z]$/.test(ch)) {
    const upper = ch.toUpperCase();
    return { code: `Key${upper}`, keyCode: upper.charCodeAt(0) };
  }
  if (/^[0-9]$/.test(ch)) {
    return { code: `Digit${ch}`, keyCode: ch.charCodeAt(0) };
  }
  if (ch === ' ') {
    return { code: 'Space', keyCode: 32 };
  }
  for (const named of Object.values(NAMED_KEYS)) {
    if (named.key === ch) {
      return { code: named.code, keyCode: named.keyCode };
    }
  }
  return { code: '', keyCode: 0 };
}

function isUpperCaseLetter(ch: string): boolean {
  return ch.toLowerCase() !== ch && ch.toUpperCase() === ch;
}

/**
 * Whether a chord read so far ends with the `+` that joins a modifier to its key, so that a comma
 * after it is the key ("Ctrl+,"). In "Ctrl++" and a bare "+" the last `+` is the key itself.
 */
function endsWithModifierPlus(chord: string): boolean {
  return chord.endsWith('+') && chord !== '+' && !chord.endsWith('++');
}

/** The chords of a sequence: "Shift+Tab, Return" is two; the comma of "Ctrl+," is a key. */
function splitChords(sequence: string): string[] {
  const out: string[] = [];
  let current = '';
  for (const ch of sequence) {
    if (ch === ',' && current.trim() !== '' && !endsWithModifierPlus(current.trim())) {
      out.push(current.trim());
      current = '';
    } else {
      current += ch;
    }
  }
  if (current.trim() !== '') {
    out.push(current.trim());
  }
  return out;
}

/**
 * Parses a key sequence as `brulion-cli app key` takes it: `"Ctrl+K"`, `"Escape"`,
 * `"Shift+Tab, Return"`. Throws an `Error` naming the part it cannot read.
 */
export function parseKeySequence(sequence: string): KeyStroke[] {
  const chords = splitChords(sequence);
  if (chords.length === 0) {
    throw new Error('The key sequence is empty');
  }
  return chords.map((chord) => {
    const modifiers: Modifiers = { ...NO_MODIFIERS };
    // "Ctrl++" and a bare "+" press the plus key.
    const endsWithPlus = chord.endsWith('+');
    const parts = (endsWithPlus ? chord.slice(0, -1) : chord).split('+').map((p) => p.trim());
    let keyName = endsWithPlus ? '+' : (parts.pop() ?? '');
    if (endsWithPlus && parts[parts.length - 1] === '') {
      parts.pop();
    }
    for (const part of parts) {
      const modifier = MODIFIER_NAMES[part.toLowerCase()];
      if (!modifier) {
        throw new Error(`Unknown modifier "${part}" in "${chord}" (Ctrl, Shift, Alt, Meta)`);
      }
      modifiers[modifier] = true;
    }
    if (keyName === '') {
      throw new Error(`No key in "${chord}"`);
    }
    if (keyName.toLowerCase() === 'backtab') {
      modifiers.shift = true;
      keyName = 'Tab';
    }
    const named = NAMED_KEYS[keyName.toLowerCase()];
    if (named) {
      return { ...named, modifiers };
    }
    const chars = Array.from(keyName);
    if (chars.length !== 1) {
      throw new Error(`Unknown key "${keyName}" in "${chord}"`);
    }
    const ch = chars[0]!;
    // A letter comes in the case the modifiers give it: "Ctrl+K" is `k`, "Ctrl+Shift+K" is `K`.
    const isLetter = ch.toLowerCase() !== ch.toUpperCase();
    const key = isLetter ? (modifiers.shift ? ch.toUpperCase() : ch.toLowerCase()) : ch;
    return { key, ...physicalKey(ch), modifiers };
  });
}

/** The key strokes that type `text`: a line break is Enter, a tab is Tab. */
export function strokesForText(text: string): KeyStroke[] {
  const out: KeyStroke[] = [];
  const chars = Array.from(text.replace(/\r\n?/g, '\n'));
  for (const ch of chars) {
    if (ch === '\n') {
      out.push({ ...NAMED_KEYS.enter!, modifiers: { ...NO_MODIFIERS } });
    } else if (ch === '\t') {
      out.push({ ...NAMED_KEYS.tab!, modifiers: { ...NO_MODIFIERS } });
    } else {
      out.push({
        key: ch,
        ...physicalKey(ch),
        modifiers: { ...NO_MODIFIERS, shift: isUpperCaseLetter(ch) },
      });
    }
  }
  return out;
}

function keyboardEvent(type: string, stroke: KeyStroke): KeyboardEvent {
  const event = new KeyboardEvent(type, {
    key: stroke.key,
    code: stroke.code,
    bubbles: true,
    cancelable: true,
    composed: true,
    ...eventView(),
    ctrlKey: stroke.modifiers.ctrl,
    shiftKey: stroke.modifiers.shift,
    altKey: stroke.modifiers.alt,
    metaKey: stroke.modifiers.meta,
  });
  // The legacy codes cannot be given to the constructor everywhere.
  const legacy = type === 'keypress' ? (stroke.key.codePointAt(0) ?? 0) : stroke.keyCode;
  for (const name of ['keyCode', 'which'] as const) {
    try {
      Object.defineProperty(event, name, { get: () => legacy });
    } catch {
      // Not configurable there: `key` and `code` carry the key.
    }
  }
  return event;
}

type TextField = HTMLInputElement | HTMLTextAreaElement;

const TEXT_INPUT_TYPES = new Set([
  'text',
  'search',
  'url',
  'tel',
  'email',
  'password',
  'number',
  'date',
  'time',
  'datetime-local',
  'month',
  'week',
]);

function isTextField(el: Element | null): el is TextField {
  if (el instanceof HTMLTextAreaElement) {
    return true;
  }
  return el instanceof HTMLInputElement && TEXT_INPUT_TYPES.has(el.type);
}

function isEditable(el: Element | null): el is HTMLElement {
  if (!(el instanceof HTMLElement)) {
    return false;
  }
  if (isTextField(el)) {
    return !el.disabled && !el.readOnly;
  }
  return el.isContentEditable;
}

/** Writes a field's value so that React sees a change (its own setter would hide it). */
function setNativeValue(el: TextField, value: string): void {
  const proto =
    el instanceof HTMLTextAreaElement
      ? window.HTMLTextAreaElement.prototype
      : window.HTMLInputElement.prototype;
  const setter = Object.getOwnPropertyDescriptor(proto, 'value')?.set;
  if (setter) {
    setter.call(el, value);
  } else {
    el.value = value;
  }
}

/** The selection of a text field as `[start, end]`; its end when the field has none (number). */
function selectionOf(el: TextField): [number, number] {
  let start: number | null = null;
  let end: number | null = null;
  try {
    start = el.selectionStart;
    end = el.selectionEnd;
  } catch {
    // Some input types have no selection.
  }
  const length = el.value.length;
  return [start ?? length, end ?? start ?? length];
}

function setSelection(el: TextField, start: number, end: number, backward = false): void {
  try {
    el.setSelectionRange(start, end, backward ? 'backward' : 'forward');
  } catch {
    // Some input types have no selection.
  }
}

function inputEvent(type: 'beforeinput' | 'input', inputType: string, data: string | null) {
  const init = {
    bubbles: true,
    cancelable: type === 'beforeinput',
    composed: true,
    inputType,
    data,
  };
  return typeof InputEvent === 'function' ? new InputEvent(type, init) : new Event(type, init);
}

/** Runs an editing command of the browser's own; false where there is none or it refused. */
function execCommand(command: string, value?: string): boolean {
  const doc = document as Document & {
    execCommand?: (command: string, showUi?: boolean, value?: string) => boolean;
  };
  if (typeof doc.execCommand !== 'function') {
    return false;
  }
  try {
    return doc.execCommand(command, false, value);
  } catch {
    return false;
  }
}

/**
 * Replaces the selection of the focused editable item with `text`, as typing does. The browser's
 * own editing command is used where it works (undo history, `beforeinput` and `input` come with
 * it); else the value is written and the events are sent by hand.
 */
function replaceSelection(el: HTMLElement, text: string, inputType: string): void {
  if (execCommand('insertText', text)) {
    return;
  }
  if (!el.dispatchEvent(inputEvent('beforeinput', inputType, text))) {
    return;
  }
  if (isTextField(el)) {
    const [start, end] = selectionOf(el);
    setNativeValue(el, el.value.slice(0, start) + text + el.value.slice(end));
    setSelection(el, start + text.length, start + text.length);
  } else {
    const selection = window.getSelection();
    if (selection && selection.rangeCount > 0 && el.contains(selection.anchorNode)) {
      const range = selection.getRangeAt(0);
      range.deleteContents();
      const node = document.createTextNode(text);
      range.insertNode(node);
      range.setStartAfter(node);
      range.collapse(true);
      selection.removeAllRanges();
      selection.addRange(range);
    } else {
      el.append(document.createTextNode(text));
    }
  }
  el.dispatchEvent(inputEvent('input', inputType, text));
}

/** What `paste` gives the focused item: the clipboard's HTML and plain text. */
export interface PasteContent {
  html: string;
  text: string;
  /** The text alone, as Chromium's Ctrl+Shift+V carries it. */
  plain: boolean;
}

/**
 * Pastes into the focused item as a paste from the clipboard does: a `paste` event carrying
 * `text/plain` (and `text/html`, unless plain) goes to it; when nothing took the event (it was
 * not cancelled), the text replaces the selection of a text field as the browser's own paste
 * would. `prevented`: the page took the paste itself.
 */
export function pasteContent(content: PasteContent): { prevented: boolean; inserted: boolean } {
  const target = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  if (!target || target === document.body) {
    return { prevented: false, inserted: false };
  }
  const data = new DataTransfer();
  if (content.text !== '') data.setData('text/plain', content.text);
  if (content.html !== '' && !content.plain) data.setData('text/html', content.html);
  const event = new ClipboardEvent('paste', {
    clipboardData: data,
    bubbles: true,
    cancelable: true,
    composed: true,
  });
  // An engine that does not take `clipboardData` from the event's init still hands this one on.
  if (!event.clipboardData) {
    Object.defineProperty(event, 'clipboardData', { value: data });
  }
  const notTaken = target.dispatchEvent(event);
  if (!notTaken) {
    return { prevented: true, inserted: false };
  }
  if (content.text === '' || !(isTextField(target) || target.isContentEditable)) {
    return { prevented: false, inserted: false };
  }
  replaceSelection(target, content.text, 'insertFromPaste');
  return { prevented: false, inserted: true };
}

const graphemeSegmenter =
  typeof Intl !== 'undefined' && 'Segmenter' in Intl
    ? new Intl.Segmenter(undefined, { granularity: 'grapheme' })
    : null;

/**
 * Where the caret may stand in `value`, in order, from 0 to its length: between grapheme
 * clusters, as a browser has it, so that an emoji ZWJ sequence, a flag or a letter with combining
 * marks (NFD `ż`) is one step. Without `Intl.Segmenter` a code point is one (a surrogate pair is
 * never split).
 */
function caretStops(value: string): number[] {
  const stops: number[] = [];
  if (graphemeSegmenter) {
    for (const { index } of graphemeSegmenter.segment(value)) {
      stops.push(index);
    }
  } else {
    let index = 0;
    for (const ch of value) {
      stops.push(index);
      index += ch.length;
    }
  }
  stops.push(value.length);
  return stops;
}

/** The caret stop before `index` (0 at the start). */
function previousStop(stops: number[], index: number): number {
  for (let i = stops.length - 1; i >= 0; i -= 1) {
    if (stops[i]! < index) {
      return stops[i]!;
    }
  }
  return 0;
}

/** The caret stop after `index` (the last one at the end). */
function nextStop(stops: number[], index: number): number {
  for (const stop of stops) {
    if (stop > index) {
      return stop;
    }
  }
  return stops[stops.length - 1]!;
}

function previousIndex(value: string, index: number): number {
  return previousStop(caretStops(value), index);
}

function nextIndex(value: string, index: number): number {
  return nextStop(caretStops(value), index);
}

/** Whether a character (a grapheme cluster) is part of a word: a combining mark goes with one. */
function isWordChar(cluster: string): boolean {
  return /^[\p{L}\p{N}\p{M}_]/u.test(cluster);
}

function previousWord(value: string, index: number): number {
  const stops = caretStops(value);
  let i = index;
  const wordBefore = (at: number) => isWordChar(value.slice(previousStop(stops, at), at));
  while (i > 0 && !wordBefore(i)) {
    i = previousStop(stops, i);
  }
  while (i > 0 && wordBefore(i)) {
    i = previousStop(stops, i);
  }
  return i;
}

function nextWord(value: string, index: number): number {
  const stops = caretStops(value);
  let i = index;
  const wordAfter = (at: number) => isWordChar(value.slice(at, nextStop(stops, at)));
  while (i < value.length && !wordAfter(i)) {
    i = nextStop(stops, i);
  }
  while (i < value.length && wordAfter(i)) {
    i = nextStop(stops, i);
  }
  return i;
}

function deleteInField(el: TextField, stroke: KeyStroke): void {
  const backward = stroke.key === 'Backspace';
  const inputType = backward ? 'deleteContentBackward' : 'deleteContentForward';
  const [selStart, selEnd] = selectionOf(el);
  let start = selStart;
  let end = selEnd;
  if (start === end) {
    if (backward) {
      start = stroke.modifiers.ctrl ? previousWord(el.value, start) : previousIndex(el.value, start);
    } else {
      end = stroke.modifiers.ctrl ? nextWord(el.value, end) : nextIndex(el.value, end);
    }
  }
  if (start === end) {
    return;
  }
  if (!el.dispatchEvent(inputEvent('beforeinput', inputType, null))) {
    return;
  }
  setNativeValue(el, el.value.slice(0, start) + el.value.slice(end));
  setSelection(el, start, start);
  el.dispatchEvent(inputEvent('input', inputType, null));
}

/** Moves (or, with Shift, stretches) the caret of a text field as an arrow, Home or End does. */
function moveCaret(el: TextField, stroke: KeyStroke): void {
  const [start, end] = selectionOf(el);
  const value = el.value;
  const backward = el.selectionDirection === 'backward';
  const anchor = backward ? end : start;
  const focus = backward ? start : end;
  const { shift, ctrl } = stroke.modifiers;
  const multiline = el instanceof HTMLTextAreaElement;
  const lineStart = (i: number) => (multiline ? value.lastIndexOf('\n', i - 1) + 1 : 0);
  const lineEnd = (i: number) => {
    if (!multiline) {
      return value.length;
    }
    const at = value.indexOf('\n', i);
    return at === -1 ? value.length : at;
  };
  let next = focus;
  switch (stroke.key) {
    case 'ArrowLeft':
      if (!shift && start !== end) {
        next = start;
      } else {
        next = ctrl ? previousWord(value, focus) : previousIndex(value, focus);
      }
      break;
    case 'ArrowRight':
      if (!shift && start !== end) {
        next = end;
      } else {
        next = ctrl ? nextWord(value, focus) : nextIndex(value, focus);
      }
      break;
    case 'Home':
      next = ctrl ? 0 : lineStart(focus);
      break;
    case 'End':
      next = ctrl ? value.length : lineEnd(focus);
      break;
    case 'ArrowUp': {
      const from = lineStart(focus);
      if (from === 0) {
        next = 0;
      } else {
        const previousStart = lineStart(from - 1);
        next = Math.min(previousStart + (focus - from), from - 1);
      }
      break;
    }
    case 'ArrowDown': {
      const from = lineStart(focus);
      const to = lineEnd(focus);
      if (to === value.length) {
        next = value.length;
      } else {
        next = Math.min(to + 1 + (focus - from), lineEnd(to + 1));
      }
      break;
    }
    default:
      return;
  }
  if (shift) {
    setSelection(el, Math.min(anchor, next), Math.max(anchor, next), next < anchor);
  } else {
    setSelection(el, next, next);
  }
}

const TABBABLE =
  'a[href], area[href], button, input:not([type="hidden"]), select, textarea, summary, ' +
  'iframe, [contenteditable=""], [contenteditable="true"], [tabindex]';

/** What Tab can stop at, in its order: positive `tabindex` first, then the document's order. */
export function tabbableElements(isShown: (el: Element) => boolean): HTMLElement[] {
  const all = Array.from(document.querySelectorAll<HTMLElement>(TABBABLE)).filter((el) => {
    if (el.tabIndex < 0 || (el as HTMLButtonElement).disabled === true) {
      return false;
    }
    if (el.closest('[inert]') !== null) {
      return false;
    }
    return isShown(el);
  });
  const ordered = all.filter((el) => el.tabIndex > 0).sort((a, b) => a.tabIndex - b.tabIndex);
  return [...ordered, ...all.filter((el) => el.tabIndex === 0)];
}

function moveFocus(backward: boolean, isShown: (el: Element) => boolean): void {
  const stops = tabbableElements(isShown);
  if (stops.length === 0) {
    return;
  }
  const active = document.activeElement;
  const at = active instanceof HTMLElement ? stops.indexOf(active) : -1;
  let next: HTMLElement | undefined;
  if (at === -1) {
    // From an item Tab does not stop at: the next stop after it in the document.
    const after = stops.filter(
      (el) =>
        active !== null &&
        active !== document.body &&
        (active.compareDocumentPosition(el) & Node.DOCUMENT_POSITION_FOLLOWING) !== 0,
    );
    const before = stops.filter((el) => !after.includes(el));
    next = backward
      ? (before[before.length - 1] ?? stops[stops.length - 1])
      : (after[0] ?? stops[0]);
  } else {
    next = stops[(at + (backward ? stops.length - 1 : 1)) % stops.length];
  }
  if (!next) {
    return;
  }
  next.focus();
  if (next instanceof HTMLInputElement && isTextField(next)) {
    try {
      next.select();
    } catch {
      // Some input types have no selection.
    }
  }
}

function isPrintable(stroke: KeyStroke): boolean {
  const { ctrl, alt, meta } = stroke.modifiers;
  return !ctrl && !alt && !meta && Array.from(stroke.key).length === 1;
}

function activates(el: Element, key: string): boolean {
  if (el instanceof HTMLButtonElement || el.tagName === 'SUMMARY') {
    return true;
  }
  if (el instanceof HTMLInputElement) {
    const buttonLike = ['button', 'submit', 'reset', 'image', 'file', 'color'].includes(el.type);
    // Space also ticks a box; Enter does not.
    return buttonLike || (key === ' ' && (el.type === 'checkbox' || el.type === 'radio'));
  }
  return key === 'Enter' && el instanceof HTMLAnchorElement && el.hasAttribute('href');
}

/** What the browser does for a key the page left alone. */
function keyDefault(target: Element, stroke: KeyStroke, isShown: (el: Element) => boolean): void {
  const { key } = stroke;
  const { ctrl, meta, alt, shift } = stroke.modifiers;
  const command = ctrl || meta;
  if (key === 'Tab' && !command && !alt) {
    moveFocus(shift, isShown);
    return;
  }
  if ((key === 'Enter' || key === ' ') && !command && !alt && activates(target, key)) {
    (target as HTMLElement).click();
    return;
  }
  if (!isEditable(target)) {
    return;
  }
  if (isPrintable(stroke)) {
    replaceSelection(target, key, 'insertText');
    return;
  }
  if (key === 'Enter' && !command && !alt) {
    if (target instanceof HTMLTextAreaElement) {
      replaceSelection(target, '\n', 'insertLineBreak');
    } else if (target instanceof HTMLInputElement) {
      // Enter in a field of a form sends the form.
      const form = target.form;
      if (form) {
        if (typeof form.requestSubmit === 'function') {
          form.requestSubmit();
        } else {
          form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
        }
      }
    } else if (!execCommand(shift ? 'insertLineBreak' : 'insertParagraph')) {
      replaceSelection(target, '\n', shift ? 'insertLineBreak' : 'insertParagraph');
    }
    return;
  }
  if (key === 'Backspace' || key === 'Delete') {
    if (isTextField(target)) {
      if (!command && execCommand(key === 'Backspace' ? 'delete' : 'forwardDelete')) {
        return;
      }
      deleteInField(target, stroke);
    } else {
      execCommand(key === 'Backspace' ? 'delete' : 'forwardDelete');
    }
    return;
  }
  if (command && !alt && key.toLowerCase() === 'a') {
    if (isTextField(target)) {
      target.select();
    } else {
      execCommand('selectAll');
    }
    return;
  }
  if (command && !alt && key.toLowerCase() === 'z') {
    execCommand(shift ? 'redo' : 'undo');
    return;
  }
  if (command && !alt && key.toLowerCase() === 'y') {
    execCommand('redo');
    return;
  }
  if (isTextField(target)) {
    moveCaret(target, stroke);
  }
}

function keyTarget(): Element {
  const active = document.activeElement;
  return active instanceof Element ? active : document.body;
}

/**
 * Presses and releases one key on the focused item. True when a handler of the page took the key
 * (called `preventDefault()` on its `keydown`), false when it was left to the browser.
 */
export function pressKey(stroke: KeyStroke, isShown: (el: Element) => boolean): boolean {
  const target = keyTarget();
  const down = keyboardEvent('keydown', stroke);
  let handled = !target.dispatchEvent(down);
  if (!handled && (isPrintable(stroke) || stroke.key === 'Enter')) {
    // The legacy event some handlers still listen to.
    handled = !target.dispatchEvent(keyboardEvent('keypress', stroke));
  }
  if (!handled && target.isConnected) {
    keyDefault(target, stroke, isShown);
  }
  // The release goes to whatever has the focus now (Tab moved it).
  keyTarget().dispatchEvent(keyboardEvent('keyup', stroke));
  return handled;
}

/**
 * Plays key strokes one after another; stops when `keepGoing` says so. With a `gapMs` the page
 * gets that long after every key (a shortcut that opens a field gives it the keyboard before the
 * next key comes); without one it gets a turn every few keys, as fast typing leaves it. Answers,
 * per key played, whether the page handled it.
 */
export async function playKeyStrokes(
  strokes: KeyStroke[],
  isShown: (el: Element) => boolean,
  keepGoing: () => boolean = () => true,
  gapMs = 0,
): Promise<boolean[]> {
  const handled: boolean[] = [];
  for (const [index, stroke] of strokes.entries()) {
    if (!keepGoing()) {
      break;
    }
    handled.push(pressKey(stroke, isShown));
    if (gapMs > 0 && index + 1 < strokes.length) {
      await sleep(gapMs);
    } else if ((index + 1) % inputTimings.typeBatch === 0) {
      await sleep(0);
    }
  }
  return handled;
}

// ---- Pointer -----------------------------------------------------------------------------------

const BUTTON_INDEX: Record<PointerButton, number> = { left: 0, middle: 1, right: 2 };
const BUTTONS_MASK: Record<PointerButton, number> = { left: 1, middle: 4, right: 2 };

interface PointerEventOptions {
  point: Point;
  button: PointerButton;
  modifiers: Modifiers;
  device: PointerDevice;
  /** A button or finger is down while this event happens. */
  pressed: boolean;
  /** The click count (`detail`). */
  detail?: number;
  bubbles?: boolean;
}

function mouseInit(type: string, options: PointerEventOptions): MouseEventInit {
  const { point, button, modifiers, pressed } = options;
  // A move reports no button of its own; press and release report the one that changed.
  const changes = /down$|up$|click$|^contextmenu$/.test(type);
  return {
    bubbles: options.bubbles ?? true,
    cancelable: true,
    composed: true,
    ...eventView(),
    detail: options.detail ?? 0,
    clientX: point.x,
    clientY: point.y,
    screenX: point.x + (window.screenX || 0),
    screenY: point.y + (window.screenY || 0),
    button: changes ? BUTTON_INDEX[button] : type.startsWith('pointer') ? -1 : 0,
    buttons: pressed ? BUTTONS_MASK[button] : 0,
    ctrlKey: modifiers.ctrl,
    shiftKey: modifiers.shift,
    altKey: modifiers.alt,
    metaKey: modifiers.meta,
  };
}

function firePointer(target: Element, type: string, options: PointerEventOptions): boolean {
  const init = {
    ...mouseInit(type, options),
    pointerId: options.device === 'touch' ? 2 : 1,
    pointerType: options.device,
    isPrimary: true,
    width: options.device === 'touch' ? 23 : 1,
    height: options.device === 'touch' ? 23 : 1,
    pressure: options.pressed ? 0.5 : 0,
  };
  const event =
    typeof PointerEvent === 'function' ? new PointerEvent(type, init) : new MouseEvent(type, init);
  return target.dispatchEvent(event);
}

function fireMouse(target: Element, type: string, options: PointerEventOptions): boolean {
  return target.dispatchEvent(new MouseEvent(type, mouseInit(type, options)));
}

/** Sends a touch event; true when the page left it alone, also where touches cannot be made. */
function fireTouch(target: Element, type: string, point: Point, modifiers: Modifiers): boolean {
  const scope = window as unknown as {
    Touch?: new (init: Record<string, unknown>) => unknown;
    TouchEvent?: new (type: string, init: Record<string, unknown>) => Event;
  };
  if (typeof scope.Touch !== 'function' || typeof scope.TouchEvent !== 'function') {
    return true;
  }
  try {
    const touch = new scope.Touch({
      identifier: 2,
      target,
      clientX: point.x,
      clientY: point.y,
      screenX: point.x,
      screenY: point.y,
      pageX: point.x + window.scrollX,
      pageY: point.y + window.scrollY,
      radiusX: 11.5,
      radiusY: 11.5,
      force: 0.5,
    });
    const ended = type === 'touchend' || type === 'touchcancel';
    return target.dispatchEvent(
      new scope.TouchEvent(type, {
        bubbles: true,
        cancelable: type !== 'touchcancel',
        composed: true,
        ...eventView(),
        touches: ended ? [] : [touch],
        targetTouches: ended ? [] : [touch],
        changedTouches: [touch],
        ctrlKey: modifiers.ctrl,
        shiftKey: modifiers.shift,
        altKey: modifiers.alt,
        metaKey: modifiers.meta,
      }),
    );
  } catch {
    return true;
  }
}

/** The item under a point of the window; `fallback` where the page cannot be hit-tested. */
export function elementAt(point: Point, fallback: Element | null = null): Element {
  const hit =
    typeof document.elementFromPoint === 'function'
      ? document.elementFromPoint(point.x, point.y)
      : null;
  return hit ?? fallback ?? document.body;
}

let hovered: WeakRef<Element> | null = null;

/** Moves the pointer onto `target`: leave the item it was on, enter this one, move. */
function hover(target: Element, options: PointerEventOptions): void {
  const previous = hovered?.deref() ?? null;
  if (previous !== target) {
    if (previous?.isConnected) {
      firePointer(previous, 'pointerout', options);
      firePointer(previous, 'pointerleave', { ...options, bubbles: false });
      if (options.device === 'mouse') {
        fireMouse(previous, 'mouseout', options);
        fireMouse(previous, 'mouseleave', { ...options, bubbles: false });
      }
    }
    firePointer(target, 'pointerover', options);
    firePointer(target, 'pointerenter', { ...options, bubbles: false });
    if (options.device === 'mouse') {
      fireMouse(target, 'mouseover', options);
      fireMouse(target, 'mouseenter', { ...options, bubbles: false });
    }
    hovered = new WeakRef(target);
  }
  firePointer(target, 'pointermove', options);
  if (options.device === 'mouse') {
    fireMouse(target, 'mousemove', options);
  }
}

const FOCUSABLE =
  'a[href], area[href], button, input:not([type="hidden"]), select, textarea, summary, ' +
  '[contenteditable=""], [contenteditable="true"], [tabindex]';

/** A press gives the focus to the item it lands on (or takes it from the one that had it). */
function focusOnPress(target: Element): void {
  const focusable = target.closest<HTMLElement>(FOCUSABLE);
  if (focusable && (focusable as HTMLButtonElement).disabled !== true) {
    if (document.activeElement !== focusable) {
      focusable.focus({ preventScroll: true });
    }
    return;
  }
  const active = document.activeElement;
  if (active instanceof HTMLElement && active !== document.body) {
    active.blur();
  }
}

/** A disabled control gets no mouse events, and neither does what is inside it. */
function isDisabledControl(target: Element): boolean {
  const control = target.closest('button, input, select, textarea, fieldset');
  return control !== null && (control as HTMLButtonElement).disabled === true;
}

export interface PressOptions {
  button?: PointerButton;
  modifiers?: Modifiers;
  device?: PointerDevice;
  /** How long the button or finger stays down. */
  holdMs?: number;
  /** The click count this press has (2 for the second click of a double click). */
  detail?: number;
  /** The item the point belongs to: the target where the page cannot be hit-tested. */
  item?: Element | null;
  /** A long press: a finger's opens the context menu and makes no click. */
  long?: boolean;
}

/**
 * Presses and releases at a point: the events a mouse button (or a finger) makes there, a click
 * included. Answers the item the press went to.
 */
export async function pressAt(point: Point, options: PressOptions = {}): Promise<Element> {
  const device = options.device ?? 'mouse';
  const base: PointerEventOptions = {
    point,
    button: options.button ?? 'left',
    modifiers: options.modifiers ?? NO_MODIFIERS,
    device,
    pressed: false,
    detail: options.detail ?? 1,
  };
  const down: PointerEventOptions = { ...base, pressed: true };
  const target = elementAt(point, options.item ?? null);
  const holdMs = options.holdMs ?? inputTimings.press;

  if (device === 'touch') {
    firePointer(target, 'pointerover', base);
    firePointer(target, 'pointerenter', { ...base, bubbles: false });
    const pointerDown = firePointer(target, 'pointerdown', down);
    const touchStart = fireTouch(target, 'touchstart', point, base.modifiers);
    await sleep(holdMs);
    if (options.long) {
      fireMouse(target, 'contextmenu', { ...base, button: 'right' });
    }
    firePointer(target, 'pointerup', base);
    const touchEnd = fireTouch(target, 'touchend', point, base.modifiers);
    firePointer(target, 'pointerout', base);
    firePointer(target, 'pointerleave', { ...base, bubbles: false });
    // The mouse events and the click a tap is followed by, unless the page took the touch.
    if (!options.long && pointerDown && touchStart && touchEnd && !isDisabledControl(target)) {
      fireMouse(target, 'mousemove', base);
      if (fireMouse(target, 'mousedown', down)) {
        focusOnPress(target);
      }
      fireMouse(target, 'mouseup', base);
      if (target.isConnected) {
        fireMouse(target, 'click', base);
      }
    }
    return target;
  }

  hover(target, base);
  if (isDisabledControl(target)) {
    await sleep(holdMs);
    return target;
  }
  // A page that cancels the pointer event gets no mouse events for that press.
  const mouseEvents = firePointer(target, 'pointerdown', down);
  if (mouseEvents && fireMouse(target, 'mousedown', down)) {
    focusOnPress(target);
  }
  if (base.button === 'right') {
    // The context menu opens while the button goes down.
    fireMouse(target, 'contextmenu', down);
  }
  await sleep(holdMs);
  // The release goes to the item under the pointer now; the click to the one that was pressed
  // when it is still there.
  const releasedOn = target.isConnected ? target : elementAt(point, null);
  firePointer(releasedOn, 'pointerup', base);
  if (mouseEvents) {
    fireMouse(releasedOn, 'mouseup', base);
  }
  if (target.isConnected) {
    if (base.button === 'left') {
      fireMouse(target, 'click', base);
    } else if (base.button === 'middle') {
      fireMouse(target, 'auxclick', base);
    }
  }
  return target;
}

/** Two clicks and the double click they make. */
export async function doubleClickAt(point: Point, options: PressOptions = {}): Promise<Element> {
  await pressAt(point, { ...options, detail: 1 });
  await sleep(inputTimings.betweenClicks);
  const target = await pressAt(point, { ...options, detail: 2 });
  if (target.isConnected && (options.button ?? 'left') === 'left') {
    fireMouse(target, 'dblclick', {
      point,
      button: 'left',
      modifiers: options.modifiers ?? NO_MODIFIERS,
      device: options.device ?? 'mouse',
      pressed: false,
      detail: 2,
    });
  }
  return target;
}

function pointBetween(from: Point, to: Point, t: number): Point {
  return { x: from.x + (to.x - from.x) * t, y: from.y + (to.y - from.y) * t };
}

function dataTransfer(): DataTransfer | null {
  try {
    return typeof DataTransfer === 'function' ? new DataTransfer() : null;
  } catch {
    return null;
  }
}

function fireDrag(target: Element, type: string, point: Point, data: DataTransfer | null): boolean {
  const init = {
    bubbles: true,
    cancelable: type !== 'dragend' && type !== 'dragleave',
    composed: true,
    ...eventView(),
    clientX: point.x,
    clientY: point.y,
    dataTransfer: data,
  };
  let event: Event;
  if (typeof DragEvent === 'function') {
    event = new DragEvent(type, init);
  } else {
    event = new MouseEvent(type, init);
    Object.defineProperty(event, 'dataTransfer', { value: data });
  }
  return target.dispatchEvent(event);
}

export interface DragOptions {
  button?: PointerButton;
  modifiers?: Modifiers;
  device?: PointerDevice;
  holdMs?: number;
  fromItem?: Element | null;
  toItem?: Element | null;
}

/**
 * Drags from one point to another. An item marked `draggable` is moved with the drag-and-drop
 * events (`dragstart` … `drop`); anything else gets the pointer pressed, moved in steps and
 * released, as sliders, splitters and drawing areas expect.
 */
export async function dragBetween(from: Point, to: Point, options: DragOptions = {}): Promise<void> {
  const device = options.device ?? 'mouse';
  const base: PointerEventOptions = {
    point: from,
    button: options.button ?? 'left',
    modifiers: options.modifiers ?? NO_MODIFIERS,
    device,
    pressed: false,
  };
  const source = elementAt(from, options.fromItem ?? null);
  const draggable = source.closest<HTMLElement>('[draggable="true"]');

  if (device === 'mouse') {
    hover(source, base);
  }
  const mouseEvents = firePointer(source, 'pointerdown', { ...base, pressed: true });
  if (device === 'touch') {
    fireTouch(source, 'touchstart', from, base.modifiers);
  } else if (mouseEvents && fireMouse(source, 'mousedown', { ...base, pressed: true })) {
    focusOnPress(source);
  }
  await sleep(options.holdMs ?? inputTimings.press);

  if (draggable && device === 'mouse') {
    const data = dataTransfer();
    if (fireDrag(draggable, 'dragstart', from, data)) {
      let over: Element | null = null;
      for (let step = 1; step <= inputTimings.dragSteps; step += 1) {
        const point = pointBetween(from, to, step / inputTimings.dragSteps);
        const under = elementAt(point, step === inputTimings.dragSteps ? (options.toItem ?? null) : source);
        fireDrag(draggable, 'drag', point, data);
        if (under !== over) {
          if (over?.isConnected) {
            fireDrag(over, 'dragleave', point, data);
          }
          fireDrag(under, 'dragenter', point, data);
          over = under;
        }
        fireDrag(under, 'dragover', point, data);
        await sleep(inputTimings.dragStep);
      }
      const dropOn = over ?? elementAt(to, options.toItem ?? null);
      fireDrag(dropOn, 'drop', to, data);
      fireDrag(draggable, 'dragend', to, data);
    }
    firePointer(source, 'pointerup', { ...base, point: to });
    return;
  }

  let under = source;
  for (let step = 1; step <= inputTimings.dragSteps; step += 1) {
    const point = pointBetween(from, to, step / inputTimings.dragSteps);
    const moving: PointerEventOptions = { ...base, point, pressed: true };
    under = elementAt(point, step === inputTimings.dragSteps ? (options.toItem ?? source) : source);
    // While a button is down the page that captured the pointer keeps getting the moves; pages
    // that did not listen on the document, where the events bubble to from either item.
    firePointer(under, 'pointermove', moving);
    if (device === 'touch') {
      fireTouch(source, 'touchmove', point, base.modifiers);
    } else if (mouseEvents) {
      fireMouse(under, 'mousemove', moving);
    }
    await sleep(inputTimings.dragStep);
  }
  const released: PointerEventOptions = { ...base, point: to };
  firePointer(under, 'pointerup', released);
  if (device === 'touch') {
    fireTouch(source, 'touchend', to, base.modifiers);
  } else if (mouseEvents) {
    fireMouse(under, 'mouseup', released);
  }
}

// ---- Scrolling ---------------------------------------------------------------------------------

interface ScrollBox {
  element: Element;
  left: number;
  top: number;
}

function canScrollBy(el: Element, dx: number, dy: number): boolean {
  const style = window.getComputedStyle(el);
  const scrolls = (overflow: string) => overflow === 'auto' || overflow === 'scroll';
  const root = el === document.scrollingElement || el === document.documentElement;
  // (A pixel of room is rounding — a zoomed page has it everywhere —, not something to scroll.)
  if (dy !== 0 && (root || scrolls(style.overflowY))) {
    const room = el.scrollHeight - el.clientHeight;
    if (dy > 0 ? el.scrollTop < room - 1 : el.scrollTop > 1) {
      return true;
    }
  }
  if (dx !== 0 && (root || scrolls(style.overflowX))) {
    const room = el.scrollWidth - el.clientWidth;
    if (dx > 0 ? el.scrollLeft < room - 1 : el.scrollLeft > 1) {
      return true;
    }
  }
  return false;
}

/** The item under the point and everything around it, innermost first. */
function ancestorsOf(target: Element): Element[] {
  const out: Element[] = [];
  for (let node: Element | null = target; node; node = node.parentElement) {
    out.push(node);
  }
  return out;
}

export interface ScrollResult {
  /** How far the content under the point moved. */
  scrolled: { dx: number; dy: number };
  target: Element;
}

/**
 * Scrolls what is under a point by `dx`, `dy` pixels: the page gets a `wheel` event and, unless
 * it cancels it, the innermost item under the point that can move that way is moved (a wheel made
 * by script scrolls nothing by itself). A finger moves the content the same way, without a wheel.
 */
export function scrollAt(
  point: Point,
  dx: number,
  dy: number,
  options: { modifiers?: Modifiers; item?: Element | null; device?: PointerDevice } = {},
): ScrollResult {
  const target = elementAt(point, options.item ?? null);
  const chain = ancestorsOf(target);
  const before: ScrollBox[] = chain.map((element) => ({
    element,
    left: element.scrollLeft,
    top: element.scrollTop,
  }));
  const scroller = chain.find((el) => canScrollBy(el, dx, dy)) ?? null;
  const modifiers = options.modifiers ?? NO_MODIFIERS;
  let moves = scroller !== null;
  if (moves && (options.device ?? 'mouse') === 'mouse') {
    const wheel = new WheelEvent('wheel', {
      bubbles: true,
      cancelable: true,
      composed: true,
      ...eventView(),
      clientX: point.x,
      clientY: point.y,
      deltaX: dx,
      deltaY: dy,
      deltaMode: 0,
      ctrlKey: modifiers.ctrl,
      shiftKey: modifiers.shift,
      altKey: modifiers.alt,
      metaKey: modifiers.meta,
    });
    moves = target.dispatchEvent(wheel);
  } else if ((options.device ?? 'mouse') === 'mouse') {
    // Nothing to move, but the page still hears the wheel (a zoom, a carousel of its own).
    target.dispatchEvent(
      new WheelEvent('wheel', {
        bubbles: true,
        cancelable: true,
        composed: true,
        ...eventView(),
        clientX: point.x,
        clientY: point.y,
        deltaX: dx,
        deltaY: dy,
        deltaMode: 0,
      }),
    );
  }
  if (moves && scroller) {
    scroller.scrollLeft += dx;
    scroller.scrollTop += dy;
    scroller.dispatchEvent(new Event('scroll', { bubbles: false }));
  }
  let most = { dx: 0, dy: 0 };
  for (const box of before) {
    const moved = { dx: box.element.scrollLeft - box.left, dy: box.element.scrollTop - box.top };
    if (Math.hypot(moved.dx, moved.dy) > Math.hypot(most.dx, most.dy)) {
      most = moved;
    }
  }
  return { scrolled: { dx: Math.round(most.dx), dy: Math.round(most.dy) }, target };
}
