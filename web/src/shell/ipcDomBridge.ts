/**
 * The window's side of the remote control (docs/CLI.md "Remote control"): what `brulion-cli app
 * find | click | type | key | wait | inspect …` and the MCP tools of `brulion-cli mcp
 * --app-control` ask of the page. The Tauri shell (`src-tauri/src/ipc_server.rs`) passes each
 * request on as a `brulion://ipc-ui-request` event with the protocol's own method name and
 * parameters, and takes the answer through the `ipc_ui_reply` command.
 *
 * The page is the "window": an item is a DOM element, its `objectName` is its `data-testid` (or
 * `id`), its `type` is its ARIA role or tag, its handle (`h12`) lives as long as the element does.
 * Input is played as DOM events (`ipcDomInput.ts`), one gesture at a time, each started and
 * answered once the page stopped changing.
 */

import { ipcUiReply, pendingRpcCalls, type IpcUiReplyPayload, type IpcUiRequestPayload } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import {
  doubleClickAt,
  dragBetween,
  inputTimings,
  NO_MODIFIERS,
  parseKeySequence,
  pasteContent,
  playKeyStrokes,
  pressAt,
  pressKey,
  scrollAt,
  strokesForText,
  type Modifiers,
  type Point,
  type PointerButton,
  type PointerDevice,
} from './ipcDomInput';
import { lastToasts } from './ipcToastLog';
import uiMethods from './ipcUiMethods.json';
import { getJsErrorSnapshot } from './jsErrorLog';
import { getQaCoverageSnapshot, observeRenderedQaMenus } from './qaCoverage';
import { applyRenderFaultAttribute, RENDER_FAULT_ATTRIBUTE } from './renderFaults';

/** The control methods the page answers (the same names the Rust side sends). */
export const IPC_UI_CONTROL_METHODS: readonly string[] = uiMethods.control;
/** Requests the shell makes of the page for its own answers (`state`, `screenshot`). */
export const IPC_UI_INTERNAL_METHODS: readonly string[] = uiMethods.internal;

/** How long the bridge waits, in milliseconds (tests shorten them). */
export const bridgeTimings = {
  /** The page counts as settled after this long without a change … */
  settleQuiet: 100,
  /** … or after this long at most. */
  settleMax: 2000,
  /** `waitFor idle`: this long without a change. */
  idleQuiet: 300,
  /** After scrolling an item into view. */
  reach: 150,
  /** Between two checks of a `waitFor`. */
  poll: 50,
  /** Between the keys of `key` (a palette that opened takes the focus in between). */
  betweenKeys: 30,
  /** The longest wait for the page's next frame (a window nobody sees draws none). */
  frame: 100,
};

type Params = Record<string, unknown>;
type Json = Record<string, unknown>;

class BridgeError extends Error {
  readonly code: string;
  readonly details: Json | undefined;

  constructor(code: string, message: string, details?: Json) {
    super(message);
    this.name = 'BridgeError';
    this.code = code;
    this.details = details;
    Object.setPrototypeOf(this, new.target.prototype);
  }
}

function fail(code: string, message: string, details?: Json): never {
  throw new BridgeError(code, message, details);
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => window.setTimeout(resolve, ms));
}

function now(): number {
  return typeof performance !== 'undefined' ? performance.now() : Date.now();
}

function str(value: unknown): string {
  return typeof value === 'string' ? value : '';
}

function int(value: unknown, fallback: number): number {
  return typeof value === 'number' && Number.isFinite(value) ? Math.trunc(value) : fallback;
}

function num(value: unknown, fallback: number): number {
  return typeof value === 'number' && Number.isFinite(value) ? value : fallback;
}

function obj(value: unknown): Params {
  return value !== null && typeof value === 'object' && !Array.isArray(value)
    ? (value as Params)
    : {};
}

// ---- The page as a window -----------------------------------------------------------------------

/** False where nothing is laid out (a test's DOM): every rectangle is empty there. */
function hasLayout(): boolean {
  const root = document.documentElement;
  return root.clientWidth > 0 && root.clientHeight > 0;
}

function windowSize(): { width: number; height: number } {
  return {
    width: window.innerWidth || document.documentElement.clientWidth,
    height: window.innerHeight || document.documentElement.clientHeight,
  };
}

/** Whether an item is drawn at all: not hidden by itself or by what it is in. */
function isShown(el: Element): boolean {
  if (!el.isConnected) {
    return false;
  }
  const checkable = el as Element & {
    checkVisibility?: (options?: Record<string, boolean>) => boolean;
  };
  if (typeof checkable.checkVisibility === 'function') {
    if (!checkable.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true })) {
      return false;
    }
  } else {
    for (let node: Element | null = el; node; node = node.parentElement) {
      const style = window.getComputedStyle(node);
      if (style.display === 'none' || style.opacity === '0') {
        return false;
      }
      if (node === el && (style.visibility === 'hidden' || style.visibility === 'collapse')) {
        return false;
      }
      if (node instanceof HTMLElement && node.hidden) {
        return false;
      }
    }
  }
  if (hasLayout()) {
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0 && rect.height <= 0) {
      return false;
    }
  }
  return true;
}

function centerOf(el: Element): Point {
  const rect = el.getBoundingClientRect();
  return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
}

/**
 * Whether an item's middle is inside the window and inside every scrolling or clipping area
 * around it — where a click would reach it (or whatever is drawn over it).
 */
function onScreen(el: Element): boolean {
  if (!hasLayout()) {
    return true;
  }
  const point = centerOf(el);
  const size = windowSize();
  if (point.x < 0 || point.y < 0 || point.x >= size.width || point.y >= size.height) {
    return false;
  }
  for (let node: Element | null = el; node; node = node.parentElement) {
    const style = window.getComputedStyle(node);
    if (style.position === 'fixed') {
      // Laid out against the window: the areas around it do not clip it.
      return true;
    }
    const parent = node.parentElement;
    if (!parent) {
      break;
    }
    const clip = window.getComputedStyle(parent);
    if (clip.overflowX !== 'visible' || clip.overflowY !== 'visible') {
      const rect = parent.getBoundingClientRect();
      if (
        point.x < rect.left ||
        point.x >= rect.right ||
        point.y < rect.top ||
        point.y >= rect.bottom
      ) {
        return false;
      }
    }
  }
  return true;
}

/** A password field, or anything marked `data-secret`: its text never leaves the app. */
function isSecret(el: Element): boolean {
  if (el instanceof HTMLInputElement && el.type === 'password') {
    return true;
  }
  return el.closest('[data-secret]') !== null;
}

const IMPLICIT_ROLES: Record<string, string> = {
  a: 'link',
  article: 'article',
  aside: 'complementary',
  button: 'button',
  dialog: 'dialog',
  form: 'form',
  h1: 'heading',
  h2: 'heading',
  h3: 'heading',
  h4: 'heading',
  h5: 'heading',
  h6: 'heading',
  img: 'img',
  li: 'listitem',
  main: 'main',
  nav: 'navigation',
  ol: 'list',
  option: 'option',
  progress: 'progressbar',
  select: 'combobox',
  summary: 'button',
  table: 'table',
  td: 'cell',
  textarea: 'textbox',
  th: 'columnheader',
  tr: 'row',
  ul: 'list',
};

const INPUT_ROLES: Record<string, string> = {
  button: 'button',
  checkbox: 'checkbox',
  email: 'textbox',
  image: 'button',
  number: 'spinbutton',
  password: 'textbox',
  radio: 'radio',
  range: 'slider',
  reset: 'button',
  search: 'searchbox',
  submit: 'button',
  tel: 'textbox',
  text: 'textbox',
  url: 'textbox',
};

function roleOf(el: Element): string {
  const explicit = el.getAttribute('role');
  if (explicit) {
    return explicit.trim().split(/\s+/)[0]!.toLowerCase();
  }
  const tag = el.localName;
  if (el instanceof HTMLInputElement) {
    return INPUT_ROLES[el.type] ?? '';
  }
  if (tag === 'a' && !el.hasAttribute('href')) {
    return '';
  }
  return IMPLICIT_ROLES[tag] ?? '';
}

/** An item's type: its ARIA role (given or implied by the tag), else its tag. */
function typeOf(el: Element): string {
  return roleOf(el) || el.localName;
}

/** Every name a `type` selector may call the item by: role, tag, an input's type. */
function typeNames(el: Element): string[] {
  const names = [el.localName];
  const role = roleOf(el);
  if (role) {
    names.push(role);
  }
  if (el instanceof HTMLInputElement) {
    names.push(el.type);
  }
  return names;
}

function objectNameOf(el: Element): string {
  return el.getAttribute('data-testid') || el.id || '';
}

function collapse(text: string): string {
  return text.normalize('NFC').replace(/\s+/g, ' ').trim();
}

const TEXT_TAGS = new Set([
  'a',
  'button',
  'caption',
  'dd',
  'dt',
  'figcaption',
  'h1',
  'h2',
  'h3',
  'h4',
  'h5',
  'h6',
  'label',
  'legend',
  'li',
  'option',
  'p',
  'summary',
  'td',
  'th',
]);

const TEXT_ROLES = new Set([
  'alert',
  'button',
  'checkbox',
  'gridcell',
  'heading',
  'link',
  'listitem',
  'menuitem',
  'menuitemcheckbox',
  'menuitemradio',
  'option',
  'radio',
  'row',
  'status',
  'switch',
  'tab',
  'tooltip',
  'treeitem',
]);

/**
 * Whether an item's text is its own: it holds text directly, or it is the kind of item a user
 * reads as one (a button, a row, a heading). A container that only holds such items is not: a
 * text selector would otherwise match the whole page.
 */
function bearsText(el: Element): boolean {
  if (TEXT_TAGS.has(el.localName) || TEXT_ROLES.has(roleOf(el))) {
    return true;
  }
  for (const node of el.childNodes) {
    if (node.nodeType === Node.TEXT_NODE && (node.nodeValue ?? '').trim() !== '') {
      return true;
    }
  }
  return false;
}

function renderedText(el: Element): string {
  const rendered = (el as HTMLElement).innerText;
  return collapse(typeof rendered === 'string' ? rendered : (el.textContent ?? ''));
}

/** The texts a user would know an item by, the one it shows first. Empty for a secret field. */
function labelsOf(el: Element): string[] {
  if (isSecret(el)) {
    return [];
  }
  const out: string[] = [];
  const add = (value: string | null | undefined) => {
    const text = collapse(value ?? '');
    if (text !== '' && !out.includes(text)) {
      out.push(text);
    }
  };
  if (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement) {
    const buttonLike =
      el instanceof HTMLInputElement &&
      ['checkbox', 'radio', 'file', 'range', 'color', 'hidden'].includes(el.type);
    if (!buttonLike) {
      add(el.value);
    }
    add(el.placeholder);
  } else if (el instanceof HTMLSelectElement) {
    add(el.selectedOptions[0]?.textContent);
  } else if (el instanceof HTMLImageElement) {
    add(el.alt);
  } else if (bearsText(el)) {
    add(renderedText(el));
  }
  add(el.getAttribute('aria-label'));
  add(el.getAttribute('title'));
  return out;
}

function textOf(el: Element): string {
  return (labelsOf(el)[0] ?? '').slice(0, 2000);
}

// ---- Handles -----------------------------------------------------------------------------------

const itemsByHandle = new Map<number, WeakRef<Element>>();
const handlesByItem = new WeakMap<Element, number>();
let nextHandle = 1;

function handleFor(el: Element): string {
  const known = handlesByItem.get(el);
  if (known !== undefined) {
    return `h${known}`;
  }
  if (itemsByHandle.size > 4096) {
    // Forget the handles of items that are gone.
    for (const [id, ref] of itemsByHandle) {
      const item = ref.deref();
      if (!item || !item.isConnected) {
        itemsByHandle.delete(id);
      }
    }
  }
  const id = nextHandle;
  nextHandle += 1;
  itemsByHandle.set(id, new WeakRef(el));
  handlesByItem.set(el, id);
  return `h${id}`;
}

/** The item of a handle; `not_found` for a handle never given out, `stale_handle` once it is gone. */
function itemFor(handle: string, param?: string): Element {
  const details = param ? { param } : undefined;
  const id = /^h\d+$/.test(handle) ? Number(handle.slice(1)) : Number.NaN;
  const ref = Number.isNaN(id) ? undefined : itemsByHandle.get(id);
  if (!ref) {
    fail('not_found', `Unknown handle ${handle} (handles come from find and state)`, details);
  }
  const item = ref.deref();
  if (!item || !item.isConnected) {
    fail('stale_handle', `The item of ${handle} is gone: find it again`, details);
  }
  return item;
}

export interface UiItem {
  handle: string;
  /** The ARIA role (given or implied), else the tag. */
  type: string;
  tag: string;
  /** `data-testid`, else `id`. */
  objectName: string;
  text: string;
  geometry: { x: number; y: number; width: number; height: number };
  visible: boolean;
  enabled: boolean;
  focus: boolean;
  /** Its middle is inside the window and every scrolling area around it. */
  onScreen: boolean;
  /** On screen, but something else is drawn over its middle (a dialog): a click lands there. */
  obscured?: boolean;
  checked?: boolean;
  secret?: boolean;
  /**
   * The selection of a `<textarea>` or a text `<input>` (a caret: `start === end`), in UTF-16 code
   * units of its value as the DOM counts them. None for other items, for input types without a text
   * selection (checkbox, number, …) and for a secret field (its caret would tell the length).
   */
  selection?: { start: number; end: number };
}

function checkedOf(el: Element): boolean | undefined {
  if (el instanceof HTMLInputElement && (el.type === 'checkbox' || el.type === 'radio')) {
    return el.checked;
  }
  for (const name of ['aria-checked', 'aria-pressed', 'aria-selected']) {
    const value = el.getAttribute(name);
    if (value === 'true' || value === 'false') {
      return value === 'true';
    }
  }
  return undefined;
}

function isEnabled(el: Element): boolean {
  if ((el as HTMLButtonElement).disabled === true) {
    return false;
  }
  return el.closest('[aria-disabled="true"], fieldset[disabled]') === null;
}

function selectionOf(el: Element): { start: number; end: number } | undefined {
  if (!(el instanceof HTMLTextAreaElement || el instanceof HTMLInputElement)) {
    return undefined;
  }
  try {
    // Null for input types without a text selection; older engines throw there instead.
    const start = el.selectionStart;
    const end = el.selectionEnd;
    return start === null || end === null ? undefined : { start, end };
  } catch {
    return undefined;
  }
}

function describe(el: Element): UiItem {
  const rect = el.getBoundingClientRect();
  const shown = isShown(el);
  const item: UiItem = {
    handle: handleFor(el),
    type: typeOf(el),
    tag: el.localName,
    objectName: objectNameOf(el),
    text: textOf(el),
    geometry: {
      x: Math.round(rect.left),
      y: Math.round(rect.top),
      width: Math.round(rect.width),
      height: Math.round(rect.height),
    },
    visible: shown,
    enabled: isEnabled(el),
    focus: document.activeElement === el,
    onScreen: shown && onScreen(el),
  };
  if (item.onScreen && !isOnTop(el)) {
    item.obscured = true;
  }
  const checked = checkedOf(el);
  if (checked !== undefined) {
    item.checked = checked;
  }
  if (isSecret(el)) {
    item.secret = true;
  } else {
    const selection = selectionOf(el);
    if (selection) {
      item.selection = selection;
    }
  }
  return item;
}

function describeFocus(): UiItem | null {
  const active = document.activeElement;
  return active instanceof Element && active !== document.body ? describe(active) : null;
}

// ---- Selecting items ---------------------------------------------------------------------------

interface Selector {
  text?: string;
  objectName?: string;
  type?: string;
  exact?: boolean;
}

function selectorOf(params: Params): Selector | null {
  const selector: Selector = {};
  if (str(params.text) !== '') {
    selector.text = str(params.text);
  }
  if (str(params.objectName) !== '') {
    selector.objectName = str(params.objectName);
  }
  if (str(params.type) !== '') {
    selector.type = str(params.type);
  }
  if (selector.text === undefined && selector.objectName === undefined && selector.type === undefined) {
    return null;
  }
  if (params.exact === true) {
    selector.exact = true;
  }
  return selector;
}

const SKIPPED_TAGS = new Set(['script', 'style', 'template', 'noscript', 'head', 'link', 'meta']);

/** Whether the walk over the page goes into an element: not into code, nor into a drawing. */
function isItem(el: Element): boolean {
  if (SKIPPED_TAGS.has(el.localName)) {
    return false;
  }
  // An icon is one item; its paths are not.
  return !(el.parentNode instanceof SVGElement);
}

/** Every item under (and including) `root`, in the document's order. */
function itemsUnder(root: Element): Element[] {
  const out: Element[] = [];
  if (!isItem(root)) {
    return out;
  }
  out.push(root);
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_ELEMENT, {
    acceptNode: (node) =>
      isItem(node as Element) ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_REJECT,
  });
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    out.push(node as Element);
  }
  return out;
}

function matches(el: Element, selector: Selector): boolean {
  if (
    selector.objectName !== undefined &&
    el.getAttribute('data-testid') !== selector.objectName &&
    el.id !== selector.objectName
  ) {
    return false;
  }
  if (selector.type !== undefined) {
    const wanted = selector.type.toLowerCase();
    if (!typeNames(el).includes(wanted)) {
      return false;
    }
  }
  if (selector.text !== undefined) {
    const labels = labelsOf(el);
    if (selector.exact) {
      const wanted = collapse(selector.text);
      if (!labels.includes(wanted)) {
        return false;
      }
    } else {
      const wanted = collapse(selector.text).toLocaleLowerCase();
      if (!labels.some((label) => label.toLocaleLowerCase().includes(wanted))) {
        return false;
      }
    }
  }
  return true;
}

const CONTROL_ROLES = new Set([
  'button',
  'checkbox',
  'link',
  'menuitem',
  'menuitemcheckbox',
  'menuitemradio',
  'option',
  'radio',
  'switch',
  'tab',
  'treeitem',
]);

/** Something a user presses as one thing, whatever is inside it. */
function isControl(el: Element): boolean {
  return CONTROL_ROLES.has(roleOf(el));
}

/** Whether a click at an item's middle would reach it (or something inside or around it). */
function isOnTop(el: Element): boolean {
  if (!hasLayout() || typeof document.elementFromPoint !== 'function') {
    return true;
  }
  if (!onScreen(el)) {
    return false;
  }
  const point = centerOf(el);
  const hit = document.elementFromPoint(point.x, point.y);
  return hit !== null && (hit === el || el.contains(hit) || hit.contains(el));
}

/**
 * The items matching a selector: those a click would reach first (what is on top — an open
 * dialog's before the page's behind it), then the rest, each group in the document's order.
 */
function select(selector: Selector, shownOnly: boolean, within: Element | null): Element[] {
  const root = within ?? document.body;
  let found = itemsUnder(root).filter((el) => matches(el, selector));
  if (selector.text !== undefined) {
    // One item per text on screen: a control stands for the caption inside it (a button, not
    // the span it holds), and otherwise the innermost item with the text stands for what is
    // around it (a heading, not the section it is in).
    const all = new Set(found);
    const controls = found.filter(isControl);
    found = found.filter((el) => {
      if (controls.some((control) => control !== el && control.contains(el))) {
        return false;
      }
      if (isControl(el)) {
        return true;
      }
      for (const inner of all) {
        if (inner !== el && el.contains(inner)) {
          return false;
        }
      }
      return true;
    });
  }
  if (shownOnly) {
    found = found.filter((el) => isShown(el));
  }
  const top: Element[] = [];
  const rest: Element[] = [];
  for (const el of found) {
    (isShown(el) && isOnTop(el) ? top : rest).push(el);
  }
  return [...top, ...rest];
}

function find(params: Params): Json {
  let within: Element | null = null;
  if (typeof params.within === 'string') {
    within = itemFor(params.within, 'within');
  }
  const selector = selectorOf(params);
  if (!selector) {
    fail('bad_params', 'find needs a text, an objectName or a type');
  }
  const visibleOnly = params.visibleOnly !== false;
  const limit = Math.max(1, int(params.limit, 50));
  const found = select(selector, visibleOnly, within);
  return { items: found.slice(0, limit).map(describe), total: found.length };
}

// ---- Targets -----------------------------------------------------------------------------------

type Target = { item: Element; point?: undefined } | { item?: undefined; point: Point };

function resolveTarget(target: Params, what = ''): Target {
  const prefix = what === '' ? '' : `${what}: `;
  const details = what === '' ? undefined : { param: what };
  if (typeof target.handle === 'string') {
    let item: Element;
    try {
      item = itemFor(target.handle);
    } catch (err) {
      if (err instanceof BridgeError) {
        fail(err.code, prefix + err.message, details);
      }
      throw err;
    }
    if (!isShown(item)) {
      fail('not_found', `${prefix}The item is not shown`, { ...details, item: describe(item) });
    }
    return { item };
  }
  if (typeof target.x === 'number' || typeof target.y === 'number') {
    const point = { x: num(target.x, Number.NaN), y: num(target.y, Number.NaN) };
    const size = windowSize();
    const inside =
      point.x >= 0 &&
      point.y >= 0 &&
      (!hasLayout() || (point.x < size.width && point.y < size.height));
    if (!inside) {
      fail(
        'bad_params',
        `${prefix}The point is outside the window (${size.width}×${size.height})`,
        details,
      );
    }
    return { point };
  }
  const selector = selectorOf(target);
  if (!selector) {
    fail('bad_params', `${prefix}A target is needed`, details);
  }
  const item = select(selector, true, null)[0];
  if (!item) {
    fail('not_found', `${prefix}No shown item matches`, { ...details, selector });
  }
  return { item };
}

interface Reached {
  point: Point;
  item: Element | null;
}

/**
 * Where to touch a target. An item off screen is scrolled into view first, as a user scrolls to
 * what they want to touch; one that still is not there (in a clipped part nothing scrolls) is not
 * touched — `off_screen` — because the point would be another item's.
 */
async function reach(target: Target, what = ''): Promise<Reached> {
  if (target.point) {
    return { point: target.point, item: null };
  }
  const item = target.item;
  const details = what === '' ? {} : { param: what };
  if (!onScreen(item)) {
    if (typeof item.scrollIntoView === 'function') {
      item.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' });
    }
    await sleep(bridgeTimings.reach);
    if (!item.isConnected) {
      fail('stale_handle', 'The item went away before it could be reached', details);
    }
    if (!onScreen(item)) {
      fail(
        'off_screen',
        'The item is outside the window, and scrolling cannot bring it in: nothing was touched',
        { ...details, item: describe(item), window: windowSize() },
      );
    }
  }
  const point = centerOf(item);
  return { point: { x: Math.round(point.x), y: Math.round(point.y) }, item };
}

function parseModifiers(value: unknown): Modifiers {
  const names =
    typeof value === 'string'
      ? value.split(/[+,\s]+/)
      : Array.isArray(value)
        ? value.map((v) => String(v))
        : [];
  const out: Modifiers = { ...NO_MODIFIERS };
  for (const raw of names) {
    const name = raw.trim().toLowerCase();
    if (name === 'ctrl' || name === 'control') {
      out.ctrl = true;
    } else if (name === 'shift') {
      out.shift = true;
    } else if (name === 'alt') {
      out.alt = true;
    } else if (name === 'meta' || name === 'cmd' || name === 'super') {
      out.meta = true;
    }
  }
  return out;
}

function buttonOf(value: unknown): PointerButton {
  return value === 'right' || value === 'middle' ? value : 'left';
}

function deviceOf(value: unknown): PointerDevice {
  return value === 'touch' ? 'touch' : 'mouse';
}

// ---- Settled, idle -----------------------------------------------------------------------------

let observer: MutationObserver | null = null;
let lastChange = 0;

function watchChanges(): void {
  if (observer || typeof MutationObserver !== 'function') {
    return;
  }
  lastChange = now();
  observer = new MutationObserver(() => {
    lastChange = now();
  });
  observer.observe(document.documentElement, {
    subtree: true,
    childList: true,
    attributes: true,
    characterData: true,
  });
}

/** A transition or an animation that will end is running (one that loops forever is not waited for). */
function isAnimating(): boolean {
  if (typeof document.getAnimations !== 'function') {
    return false;
  }
  return document.getAnimations().some((animation) => {
    if (animation.playState !== 'running') {
      return false;
    }
    const end = animation.effect?.getComputedTiming().endTime;
    return typeof end === 'number' && Number.isFinite(end);
  });
}

function isQuiet(quietMs: number): boolean {
  watchChanges();
  // Changes made in this very turn have not been reported yet.
  if (observer && observer.takeRecords().length > 0) {
    lastChange = now();
  }
  return now() - lastChange >= quietMs && !isAnimating();
}

/** Waits until the page stopped changing for `quietMs`, at most `maxMs`. True when it did. */
async function settle(quietMs: number, maxMs: number): Promise<boolean> {
  watchChanges();
  const started = now();
  for (;;) {
    if (isQuiet(quietMs)) {
      return true;
    }
    if (now() - started >= maxMs) {
      return false;
    }
    await sleep(20);
  }
}

let queuedInputs = 0;

/** Nothing moving, nothing loading, no input waiting, every request to the backend answered. */
function isIdle(): boolean {
  return (
    useAppStore.getState().ready &&
    pendingRpcCalls() === 0 &&
    queuedInputs === 0 &&
    isQuiet(bridgeTimings.idleQuiet)
  );
}

// ---- One gesture at a time ---------------------------------------------------------------------

const cancelled = new Set<number>();
let inputQueue: Promise<unknown> = Promise.resolve();

/**
 * Runs `job` after the gestures asked for before it, once the page settled (a popup that opened
 * has taken the keyboard by then). A request whose client left meanwhile is dropped.
 */
function queueInput<T>(reqId: number, job: () => Promise<T>): Promise<T> {
  queuedInputs += 1;
  const run = inputQueue.then(async () => {
    try {
      if (cancelled.delete(reqId)) {
        fail('failed', 'The client left before its input was played');
      }
      await settle(bridgeTimings.settleQuiet, bridgeTimings.settleMax);
      return await job();
    } finally {
      queuedInputs -= 1;
    }
  });
  inputQueue = run.catch(() => undefined);
  return run;
}

async function settled<T>(answer: () => T): Promise<T> {
  await settle(bridgeTimings.settleQuiet, bridgeTimings.settleMax);
  return answer();
}

// ---- Pointer -----------------------------------------------------------------------------------

async function pointer(method: string, params: Params): Promise<Json> {
  const device = deviceOf(params.device);
  const button = buttonOf(params.button);
  const modifiers = parseModifiers(params.modifiers);
  const hasTarget =
    typeof params.handle === 'string' ||
    typeof params.x === 'number' ||
    typeof params.y === 'number' ||
    selectorOf(params) !== null;
  let reached: Reached;
  if (method === 'scroll' && !hasTarget) {
    const size = windowSize();
    reached = { point: { x: Math.round(size.width / 2), y: Math.round(size.height / 2) }, item: null };
  } else {
    reached = await reach(resolveTarget(params));
  }
  const { point, item } = reached;
  const answer = (extra: Json = {}): Json => {
    const out: Json = { x: point.x, y: point.y, device };
    if (item?.isConnected) {
      out.item = describe(item);
    }
    out.windowActive = document.hasFocus();
    return { ...out, ...extra };
  };

  if (method === 'scroll') {
    const dx = num(params.dx, 0);
    const dy = num(params.dy, 0);
    const { scrolled } = scrollAt(point, dx, dy, { modifiers, item, device });
    // A finger moves content only where something under it can move that way; elsewhere a real
    // one would press what it is on, so nothing is touched and the answer says so.
    const touched = device === 'touch' ? { touched: scrolled.dx !== 0 || scrolled.dy !== 0 } : {};
    return settled(() => answer({ scrolled, ...touched }));
  }
  if (method === 'doubleClick') {
    await doubleClickAt(point, { button, modifiers, device, item });
    return settled(() => answer());
  }
  if (method === 'longPress') {
    const holdMs = Math.min(10_000, Math.max(100, int(params.ms, 800)));
    await pressAt(point, { button, modifiers, device, item, holdMs, long: true });
    return settled(() => answer());
  }
  const pressed = await pressAt(point, { button, modifiers, device, item });
  // The item the press went to: where a click that did nothing landed.
  const grabbedBy = pressed.isConnected ? describe(pressed) : {};
  return settled(() => answer(device === 'mouse' ? { pressGrabbedBy: grabbedBy } : {}));
}

async function drag(params: Params): Promise<Json> {
  const from = resolveTarget(obj(params.from), 'from');
  const to = resolveTarget(obj(params.to), 'to');
  const device = deviceOf(params.device);
  const start = await reach(from, 'from');
  // Both ends on screen: scrolling to the end now would move the start away.
  if (to.item && !onScreen(to.item)) {
    fail(
      'off_screen',
      'The to item is outside the window, and scrolling cannot bring it in: nothing was touched',
      { param: 'to', item: describe(to.item) },
    );
  }
  const endPoint = to.item ? centerOf(to.item) : to.point;
  const end = { x: Math.round(endPoint.x), y: Math.round(endPoint.y) };
  await dragBetween(start.point, end, {
    button: buttonOf(params.button),
    modifiers: parseModifiers(params.modifiers),
    device,
    holdMs: Math.max(inputTimings.press, int(params.holdMs, 0)),
    fromItem: start.item,
    toItem: to.item ?? null,
  });
  return settled(() => ({ from: start.point, to: end, device }));
}

// ---- Keys --------------------------------------------------------------------------------------

/**
 * Resolves once the page's next frame has run all of its callbacks, or after `bridgeTimings.frame`
 * where no frame comes.
 */
function frameDone(): Promise<void> {
  return new Promise((resolve) => {
    const timer = window.setTimeout(resolve, bridgeTimings.frame);
    if (typeof window.requestAnimationFrame !== 'function') {
      return;
    }
    window.requestAnimationFrame(() => {
      // A task of its own: the callbacks the page asked for after this one have run by then.
      window.setTimeout(() => {
        window.clearTimeout(timer);
        resolve();
      }, 0);
    });
  });
}

/**
 * Gives the page its time with a key it took for itself (`preventDefault()` on the `keydown`).
 *
 * The block editor closes a bracket that way: it hands React the text with the pair in it and
 * asks the next frame to put the caret between the two. A character typed before that goes into
 * the field as it stood before the key, and React then takes that text for the newest, without
 * the pair. So the page gets React's commit and one frame.
 *
 * A key that left the backend something to answer (Enter there makes a block, which takes the
 * keyboard once it is drawn) is waited for as a command of its own would be: the answers, what
 * the page makes of them, and the page settled. False when `settleMax` was not enough for that —
 * a call that takes long, a page that never rests: not this key's doing — and the caller, by
 * passing the answer back as `patient`, gives the keys after it their frame only.
 */
async function pageTookKey(patient: boolean): Promise<boolean> {
  // React's commit, and the handler's own promises up to what they ask of the backend.
  await sleep(0);
  const asked = pendingRpcCalls() > 0;
  await frameDone();
  if (!patient || (!asked && pendingRpcCalls() === 0)) {
    return patient;
  }
  const started = now();
  // Whether the page has had its turn with the answers that came.
  let drawn = false;
  for (;;) {
    if (pendingRpcCalls() > 0) {
      drawn = false;
    } else if (!drawn) {
      // The last answer may have come in the turn before this one (a busy machine runs the two
      // back to back). What the page makes of it is still to come then — React commits the new
      // block in a task of its own — and until it does the page is as quiet as it was while it
      // waited: the next key would go where this one was typed. So, as after the key itself,
      // the page gets React's commit and one frame before its quiet counts.
      await sleep(0);
      await frameDone();
      drawn = true;
      continue;
    } else if (isQuiet(bridgeTimings.settleQuiet)) {
      return true;
    }
    if (now() - started >= bridgeTimings.settleMax) {
      return false;
    }
    await sleep(20);
  }
}

async function typeText(params: Params, reqId: number): Promise<Json> {
  const text = str(params.text);
  if (text === '') {
    fail('bad_params', 'Nothing to type', { param: 'text' });
  }
  if (Array.from(text).length > 20_000) {
    fail('bad_params', 'At most 20000 characters at once', { param: 'text' });
  }
  let keys = 0;
  let patient = true;
  for (const stroke of strokesForText(text)) {
    // Typing stops when the client leaves (a command line interrupted).
    if (cancelled.has(reqId)) {
      break;
    }
    const taken = pressKey(stroke, isShown);
    keys += 1;
    if (taken) {
      // Also after the last key: the next command types where this one left the caret.
      patient = await pageTookKey(patient);
    } else if (keys % inputTimings.typeBatch === 0) {
      // Keys the page left alone come as fast typing does: it gets a turn every few of them.
      await sleep(0);
    }
  }
  cancelled.delete(reqId);
  return settled(() => ({ keys, focusedItem: describeFocus() }));
}

async function paste(params: Params): Promise<Json> {
  const html = str(params.html);
  const text = str(params.text);
  const plain = params.plain === true;
  if (html === '' && text === '') {
    fail('bad_params', 'Nothing to paste: give html or text', { param: 'text' });
  }
  if (plain && text === '') {
    fail('bad_params', 'A plain paste pastes text', { param: 'text' });
  }
  const { prevented, inserted } = pasteContent({ html, text, plain });
  // The page answers a converted paste later (`editor.pasteHtml`): let it settle first.
  return settled(() => ({ prevented, inserted, focusedItem: describeFocus() }));
}

async function pressKeys(params: Params, reqId: number): Promise<Json> {
  let parsed;
  try {
    parsed = parseKeySequence(str(params.sequence));
  } catch (err) {
    fail('bad_params', err instanceof Error ? err.message : String(err), { param: 'sequence' });
  }
  const count = Math.max(1, int(params.count, 1));
  if (parsed.length * count > 1000) {
    fail('bad_params', 'At most 1000 keys at once', { param: 'sequence' });
  }
  const strokes = Array.from({ length: count }, () => parsed).flat();
  const handled = await playKeyStrokes(
    strokes,
    isShown,
    () => !cancelled.has(reqId),
    bridgeTimings.betweenKeys,
  );
  cancelled.delete(reqId);
  return settled(() => ({ keys: handled.length, handled, focusedItem: describeFocus() }));
}

// ---- Routes, waiting ---------------------------------------------------------------------------

/** What the main view shows, as `state` and `navigate` name it. */
function currentRoute(): Json {
  const state = useAppStore.getState();
  const route: Json = { view: state.activeDestination };
  if (state.activeDestination === 'page' && state.activePageId) {
    route.path = state.activePageId;
  }
  if (state.activeDestination === 'tags' && state.activeTag) {
    route.tag = state.activeTag;
  }
  if (state.activeDestination === 'calendar' && state.selectedCalendarDate) {
    route.date = state.selectedCalendarDate;
  }
  return route;
}

/** Whether the main view shows the route wanted: its view, and the page, tag or day when given. */
function routeMatches(wanted: Params): boolean {
  const state = useAppStore.getState();
  const view = str(wanted.destination) || str(wanted.view);
  if (view !== '' && view !== state.activeDestination) {
    return false;
  }
  const page = str(wanted.pageId) || str(wanted.path);
  if (page !== '' && page !== (state.activePageId ?? '')) {
    return false;
  }
  if (str(wanted.tag) !== '' && str(wanted.tag) !== (state.activeTag ?? '')) {
    return false;
  }
  if (str(wanted.date) !== '' && state.activeDestination === 'calendar') {
    return str(wanted.date) === state.selectedCalendarDate;
  }
  return true;
}

async function waitFor(params: Params, reqId: number): Promise<Json> {
  const route = params.route === undefined ? null : obj(params.route);
  const selector = selectorOf(params);
  const handle = str(params.handle);
  const gone = params.gone === true;
  const idle = params.idle === true;
  const ms = Math.min(120_000, Math.max(0, int(params.ms, 5000)));
  const started = now();

  const handleItem = (): Element | null => {
    try {
      return itemFor(handle);
    } catch {
      return null;
    }
  };
  if (handle !== '') {
    // An unknown handle never shows up; a gone item only satisfies `gone`.
    try {
      itemFor(handle, 'handle');
    } catch (err) {
      if (!(err instanceof BridgeError) || err.code === 'not_found' || !gone) {
        throw err;
      }
    }
  }
  const satisfied = (): boolean => {
    if (route && !routeMatches(route)) {
      return false;
    }
    if (selector) {
      const found = select(selector, true, null).length > 0;
      if (found === gone) {
        return false;
      }
    }
    if (handle !== '') {
      const item = handleItem();
      const there = item !== null && isShown(item);
      if (there === gone) {
        return false;
      }
    }
    return !idle || isIdle();
  };
  const answer = (): Json => {
    const out: Json = { waitedMs: Math.round(now() - started), route: currentRoute() };
    // The item that showed up (not for `gone`).
    if (!gone) {
      const item = selector ? select(selector, true, null)[0] : handle !== '' ? handleItem() : null;
      if (item) {
        out.item = describe(item);
      }
    }
    return out;
  };

  for (;;) {
    if (cancelled.delete(reqId)) {
      fail('failed', 'The client left');
    }
    if (satisfied()) {
      return answer();
    }
    if (now() - started >= ms) {
      fail('timeout', `The condition did not hold within ${ms} ms`, {
        route: currentRoute(),
        // The shell's `open` and `navigate` are dropped by a page that has not loaded its
        // notebook yet (useNativeAppEvents): a route that never came may be one of them.
        ready: useAppStore.getState().ready,
        idle: isIdle(),
      });
    }
    await sleep(bridgeTimings.poll);
  }
}

// ---- Inspecting and changing items --------------------------------------------------------------

const INSPECTED_STYLES = [
  'display',
  'position',
  'color',
  'background-color',
  'opacity',
  'font-family',
  'font-size',
  'font-weight',
  'line-height',
  'border-radius',
  'padding',
  'margin',
  'overflow',
  'z-index',
  'cursor',
] as const;

function propertiesOf(el: Element): Json {
  const attributes: Json = {};
  const secret = isSecret(el);
  for (const attribute of el.attributes) {
    if (secret && attribute.name === 'value') {
      continue;
    }
    attributes[attribute.name] = attribute.value.slice(0, 500);
  }
  const computed = window.getComputedStyle(el);
  const style: Json = {};
  for (const name of INSPECTED_STYLES) {
    const value = computed.getPropertyValue(name);
    if (value !== '') {
      style[name] = value;
    }
  }
  return { attributes, style };
}

interface InspectBudget {
  left: number;
  count: number;
  truncated: boolean;
}

function inspectItem(el: Element, depth: number, properties: boolean, budget: InspectBudget): Json {
  budget.left -= 1;
  budget.count += 1;
  const children = Array.from(el.children).filter(isItem);
  const out: Json = { ...describe(el), childCount: children.length };
  if (properties) {
    out.properties = propertiesOf(el);
  }
  if (depth <= 0 || children.length === 0) {
    return out;
  }
  const kids: Json[] = [];
  for (const child of children) {
    if (budget.left <= 0) {
      budget.truncated = true;
      break;
    }
    kids.push(inspectItem(child, depth - 1, properties, budget));
  }
  out.children = kids;
  return out;
}

function inspect(params: Params): Json {
  const root = typeof params.handle === 'string' ? itemFor(params.handle, 'handle') : document.body;
  const depth = Math.min(8, Math.max(0, int(params.depth, 3)));
  const limit = Math.min(2000, Math.max(1, int(params.limit, 500)));
  const budget: InspectBudget = { left: limit, count: 0, truncated: false };
  const tree = inspectItem(root, depth, params.properties === true, budget);
  return { root: tree, items: budget.count, truncated: budget.truncated };
}

const ITEM_PROPERTIES = new Set([
  'value',
  'checked',
  'scrollTop',
  'scrollLeft',
  'hidden',
  'disabled',
  'open',
  'className',
  'textContent',
]);

/**
 * Attributes that run code or load something: not written, whoever asks (the page's content
 * policy would stop most; a design experiment needs none of them).
 */
function isActiveAttribute(name: string): boolean {
  const lower = name.toLowerCase();
  return (
    lower.startsWith('on') ||
    ['href', 'src', 'srcdoc', 'srcset', 'action', 'formaction', 'data', 'poster', 'ping'].includes(
      lower.replace(/^xlink:/, ''),
    )
  );
}

function kebab(name: string): string {
  return name.replace(/[A-Z]/g, (letter) => `-${letter.toLowerCase()}`);
}

/** How a property name is written: an attribute, one of the item's own values, or a style. */
function propertyKind(el: Element, name: string): { kind: 'attribute' | 'item' | 'style'; key: string } | null {
  if (name.startsWith('attr.')) {
    return { kind: 'attribute', key: name.slice(5) };
  }
  if (name.startsWith('aria-') || name.startsWith('data-')) {
    return { kind: 'attribute', key: name };
  }
  if (ITEM_PROPERTIES.has(name)) {
    return { kind: 'item', key: name };
  }
  const key = kebab(name.startsWith('style.') ? name.slice(6) : name);
  const style = (el as HTMLElement).style as CSSStyleDeclaration | undefined;
  if (!style || key === '') {
    return null;
  }
  if (key.startsWith('--') || name.startsWith('style.')) {
    return { kind: 'style', key };
  }
  const camel = key.replace(/-([a-z])/g, (_, letter: string) => letter.toUpperCase());
  return camel in style ? { kind: 'style', key } : null;
}

function setProperty(params: Params): Json {
  const handle = str(params.handle);
  const el = itemFor(handle, 'handle');
  const name = str(params.name).trim();
  const kind = propertyKind(el, name);
  if (!kind) {
    fail(
      'bad_params',
      `${name === '' ? 'A property name is needed' : `Unknown property "${name}"`}: a style ` +
        '(opacity, font-size, --brulion-accent), an attribute (aria-label, data-…, attr.title) ' +
        `or one of ${[...ITEM_PROPERTIES].join(', ')}`,
      { param: 'name' },
    );
  }
  const value = params.value;
  if (isSecret(el) && kind.kind === 'item' && (kind.key === 'value' || kind.key === 'textContent')) {
    fail('refused', "A password field's text stays in the app", { param: 'name' });
  }
  let before: unknown;
  let after: unknown;
  if (kind.kind === 'attribute') {
    if (isActiveAttribute(kind.key)) {
      fail('refused', `The attribute ${kind.key} runs code or loads something: it is not written`, {
        param: 'name',
      });
    }
    before = el.getAttribute(kind.key);
    if (value === null || value === undefined) {
      el.removeAttribute(kind.key);
    } else {
      el.setAttribute(kind.key, typeof value === 'string' ? value : JSON.stringify(value));
    }
    after = el.getAttribute(kind.key);
    if (kind.key === RENDER_FAULT_ATTRIBUTE) {
      // The tests' way to see a view fail in the real window (docs/TAURI.md "When a view fails
      // to render"): the boundary named by the value fails to render until the attribute is
      // written again (another name, or null). `revert` writes the old value back, so it ends
      // the fault too.
      applyRenderFaultAttribute(
        typeof before === 'string' ? before : null,
        typeof after === 'string' ? after : null,
      );
    }
  } else if (kind.kind === 'style') {
    const style = (el as HTMLElement).style;
    const computed = () => window.getComputedStyle(el).getPropertyValue(kind.key).trim();
    before = computed() || style.getPropertyValue(kind.key);
    if (value === null || value === undefined || value === '') {
      style.removeProperty(kind.key);
    } else {
      const text = typeof value === 'string' ? value : String(value);
      style.setProperty(kind.key, text);
      if (style.getPropertyValue(kind.key) === '') {
        fail('bad_params', `"${text}" is no value of ${kind.key}`, { param: 'value' });
      }
    }
    after = computed() || style.getPropertyValue(kind.key);
  } else {
    const record = el as unknown as Record<string, unknown>;
    before = record[kind.key];
    if (before === undefined) {
      fail('bad_params', `The item has no ${kind.key}`, { param: 'name' });
    }
    if ((el as HTMLInputElement).readOnly === true && kind.key === 'value') {
      fail('refused', 'The field is read-only', { param: 'name' });
    }
    if (kind.key === 'value' && (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement)) {
      // Through the element's own setter and an input event, so the page hears of it.
      const proto =
        el instanceof HTMLTextAreaElement
          ? window.HTMLTextAreaElement.prototype
          : window.HTMLInputElement.prototype;
      const setter = Object.getOwnPropertyDescriptor(proto, 'value')?.set;
      const text = value === null || value === undefined ? '' : String(value);
      if (setter) {
        setter.call(el, text);
      } else {
        el.value = text;
      }
      el.dispatchEvent(new Event('input', { bubbles: true }));
      el.dispatchEvent(new Event('change', { bubbles: true }));
    } else if (kind.key === 'checked' && el instanceof HTMLInputElement) {
      if (el.checked !== Boolean(value)) {
        el.click();
      }
    } else {
      record[kind.key] = typeof before === 'boolean' ? Boolean(value) : value;
    }
    after = record[kind.key];
  }
  return { handle, name, before: before ?? null, after: after ?? null };
}

// ---- What the window shows (for `state`) --------------------------------------------------------

const POPUPS = '[role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"], dialog[open]';
const POPUP_HEALTH_SELECTOR = [
  '[role="menu"]',
  '[role="tooltip"]',
  '[data-testid="editor-autocomplete"]',
  '[data-testid="slash-date-picker"]',
  '[data-testid="itable-sort-filter-popover"]',
  '[data-testid="base-columns-popover"]',
  '[data-testid="date-chip-menu"]',
  '[data-testid="task-date-popover"]',
  '[data-testid="page-icon-cover-popover"]',
  '[data-testid="split-view-picker"]',
  '[data-testid="allpages-bulk-tag-popover"]',
  '.met-img[data-bar-open="true"] .met-img__bar',
].join(', ');
const POPUP_ACTION_SELECTOR =
  'button:not([disabled]), [role="menuitem"]:not([aria-disabled="true"]), [role="option"]:not([aria-disabled="true"]), a[href], input:not([disabled]), select:not([disabled])';

function inspectOpenPopupsHealth(): Json[] {
  if (!hasLayout()) return [];
  const size = windowSize();
  const tol = 2;
  const out: Json[] = [];
  for (const el of document.querySelectorAll(POPUP_HEALTH_SELECTOR)) {
    if (!isShown(el)) continue;
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) continue;
    const clippedEdges: string[] = [];
    if (rect.left < -tol) clippedEdges.push('left');
    if (rect.right > size.width + tol) clippedEdges.push('right');
    if (rect.top < -tol) clippedEdges.push('top');
    if (rect.bottom > size.height + tol) clippedEdges.push('bottom');

    const obscuredItems: string[] = [];
    for (const item of el.querySelectorAll(POPUP_ACTION_SELECTOR)) {
      if (!isShown(item) || !onScreen(item)) continue;
      if (!isOnTop(item)) {
        obscuredItems.push(objectNameOf(item) || textOf(item) || typeOf(item));
      }
    }

    out.push({
      objectName: objectNameOf(el),
      role: roleOf(el) || el.localName,
      placement: el.getAttribute('data-placement') || null,
      rect: {
        left: Math.round(rect.left),
        top: Math.round(rect.top),
        right: Math.round(rect.right),
        bottom: Math.round(rect.bottom),
        width: Math.round(rect.width),
        height: Math.round(rect.height),
      },
      clippedEdges,
      obscuredItems,
    });
  }
  return out;
}

function layoutHealth(): Json {
  const docEl = document.documentElement;
  const scrollWidth = docEl.scrollWidth;
  const clientWidth = docEl.clientWidth;
  const renderErrorEl = document.querySelector<HTMLElement>('[data-testid="render-error"]');
  const renderError = renderErrorEl
    ? collapse(renderErrorEl.innerText || renderErrorEl.textContent || 'render-error').slice(0, 300)
    : null;
  const bodyText = (document.body?.innerText || document.body?.textContent || '').trim();
  const popups = inspectOpenPopupsHealth();
  const clippedPopups = popups.filter(
    (p) =>
      (Array.isArray(p.clippedEdges) && p.clippedEdges.length > 0) ||
      (Array.isArray(p.obscuredItems) && p.obscuredItems.length > 0),
  );
  return {
    scrollWidth,
    clientWidth,
    overflow: clientWidth > 0 && scrollWidth > clientWidth + 1,
    renderError,
    bodyLength: bodyText.length,
    popups,
    clippedPopups,
  };
}

function uiState(): Json {
  observeRenderedQaMenus();
  const state = useAppStore.getState();
  const size = windowSize();
  return {
    ready: state.ready,
    currentRoute: currentRoute(),
    canGoBack: state.historyBack.length > 0,
    focusedItem: describeFocus(),
    openPopups: Array.from(document.querySelectorAll(POPUPS))
      .filter(isShown)
      .map((el) => ({
        type: typeOf(el),
        objectName: objectNameOf(el),
        handle: handleFor(el),
        text: collapse(el.getAttribute('aria-label') ?? ''),
      })),
    lastToasts: lastToasts(10),
    window: {
      width: size.width,
      height: size.height,
      visible: document.visibilityState === 'visible',
      active: document.hasFocus(),
      devicePixelRatio: window.devicePixelRatio || 1,
    },
    touchUi: typeof window.matchMedia === 'function' && window.matchMedia('(pointer: coarse)').matches,
    qaCoverage: getQaCoverageSnapshot(),
    layoutHealth: layoutHealth(),
    jsErrors: getJsErrorSnapshot(),
  };
}

// ---- Requests ----------------------------------------------------------------------------------

async function run(req: IpcUiRequestPayload): Promise<unknown> {
  const params = obj(req.params);
  switch (req.method) {
    case 'find':
      return find(params);
    case 'inspect':
      return inspect(params);
    case 'waitFor':
      return waitFor(params, req.reqId);
    case 'uiState':
      return uiState();
    case 'settle': {
      const quiet = await settle(
        int(params.quietMs, bridgeTimings.settleQuiet),
        int(params.maxMs, bridgeTimings.settleMax),
      );
      const size = windowSize();
      return { settled: quiet, ...size, devicePixelRatio: window.devicePixelRatio || 1 };
    }
    case 'cancel':
      // The client of that request left: its queued input is dropped, its typing stops.
      cancelled.add(int(params.reqId, -1));
      return { cancelled: true };
    case 'click':
    case 'doubleClick':
    case 'longPress':
    case 'scroll':
      return queueInput(req.reqId, () => pointer(req.method, params));
    case 'drag':
      return queueInput(req.reqId, () => drag(params));
    case 'type':
      return queueInput(req.reqId, () => typeText(params, req.reqId));
    case 'paste':
      return queueInput(req.reqId, () => paste(params));
    case 'key':
      return queueInput(req.reqId, () => pressKeys(params, req.reqId));
    case 'setProperty':
      return queueInput(req.reqId, () => Promise.resolve(setProperty(params)));
    default:
      return fail('unknown_method', `The window does not answer "${req.method}"`);
  }
}

export async function executeIpcUiRequest(req: IpcUiRequestPayload): Promise<IpcUiReplyPayload> {
  // The page's quiet is counted from the bridge's first request, whatever it asks: started by the
  // first `idle` instead, a wait that never asked for one (a route's) would report the page busy
  // when it gave up — its changes counted from that very moment.
  watchChanges();
  try {
    const result = await run(req);
    return { reqId: req.reqId, ok: true, result };
  } catch (err) {
    if (err instanceof BridgeError) {
      return {
        reqId: req.reqId,
        ok: false,
        errorCode: err.code,
        errorMessage: err.message,
        ...(err.details ? { errorDetails: err.details } : {}),
      };
    }
    return {
      reqId: req.reqId,
      ok: false,
      errorCode: 'failed',
      errorMessage: err instanceof Error ? err.message : String(err),
    };
  }
}

export function handleIncomingIpcUiRequest(req: IpcUiRequestPayload): void {
  void executeIpcUiRequest(req).then((reply) => ipcUiReply(reply));
}
