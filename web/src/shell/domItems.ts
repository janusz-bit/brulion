/**
 * The DOM vocabulary shared by the remote control's bridge (`ipcDomBridge.ts`) and the layout
 * probe (`layoutProbe.ts`): what counts as shown, on screen and on top, the role and the type of an
 * item, the texts a user knows it by. One definition each, so the two never disagree about what
 * is on the screen.
 */

import type { Point } from './ipcDomInput';

/** False where nothing is laid out (a test's DOM): every rectangle is empty there. */
export function hasLayout(): boolean {
  const root = document.documentElement;
  return root.clientWidth > 0 && root.clientHeight > 0;
}

export function windowSize(): { width: number; height: number } {
  return {
    width: window.innerWidth || document.documentElement.clientWidth,
    height: window.innerHeight || document.documentElement.clientHeight,
  };
}

/** Whether an item is drawn at all: not hidden by itself or by what it is in. */
export function isShown(el: Element): boolean {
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

export function centerOf(el: Element): Point {
  const rect = el.getBoundingClientRect();
  return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
}

/**
 * Whether an item's middle is inside the window and inside every scrolling or clipping area
 * around it — where a click would reach it (or whatever is drawn over it).
 */
export function onScreen(el: Element): boolean {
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
      const untransformed = !clip.transform || clip.transform === 'none';
      const left = untransformed ? rect.left + parent.clientLeft : rect.left;
      const top = untransformed ? rect.top + parent.clientTop : rect.top;
      const right =
        untransformed && parent.clientWidth > 0
          ? Math.min(rect.right, left + parent.clientWidth)
          : rect.right;
      const bottom =
        untransformed && parent.clientHeight > 0
          ? Math.min(rect.bottom, top + parent.clientHeight)
          : rect.bottom;
      if (point.x < left || point.x >= right || point.y < top || point.y >= bottom) {
        return false;
      }
    }
  }
  return true;
}

/** A password field, or anything marked `data-secret`: its text never leaves the app. */
export function isSecret(el: Element): boolean {
  if (el instanceof HTMLInputElement && el.type === 'password') {
    return true;
  }
  return el.closest('[data-secret]') !== null;
}

export const IMPLICIT_ROLES: Record<string, string> = {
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

export const INPUT_ROLES: Record<string, string> = {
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

export function roleOf(el: Element): string {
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
export function typeOf(el: Element): string {
  return roleOf(el) || el.localName;
}

/** Every name a `type` selector may call the item by: role, tag, an input's type. */
export function typeNames(el: Element): string[] {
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

export function objectNameOf(el: Element): string {
  return el.getAttribute('data-testid') || el.id || '';
}

/** Text as it is read: a soft hyphen only says where a word may break, so it is left out. */
export function collapse(text: string): string {
  return text.normalize('NFC').replace(/\u00AD/g, '').replace(/\s+/g, ' ').trim();
}

export const TEXT_TAGS = new Set([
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

export const TEXT_ROLES = new Set([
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
export function bearsText(el: Element): boolean {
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

export function renderedText(el: Element): string {
  const rendered = (el as HTMLElement).innerText;
  return collapse(typeof rendered === 'string' ? rendered : (el.textContent ?? ''));
}

/** The texts a user would know an item by, the one it shows first. Empty for a secret field. */
export function labelsOf(el: Element): string[] {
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

export function textOf(el: Element): string {
  return (labelsOf(el)[0] ?? '').slice(0, 2000);
}


export const CONTROL_ROLES = new Set([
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
export function isControl(el: Element): boolean {
  return CONTROL_ROLES.has(roleOf(el));
}

function isScrollableContainer(el: Element): boolean {
  const style = window.getComputedStyle(el);
  const scrollsAxis = (overflow: string) =>
    overflow === 'auto' || overflow === 'scroll' || overflow === 'overlay';
  return (
    (scrollsAxis(style.overflowX || style.overflow) && el.scrollWidth > el.clientWidth) ||
    (scrollsAxis(style.overflowY || style.overflow) && el.scrollHeight > el.clientHeight)
  );
}

/** Whether a click at an item's middle would reach it (or something inside or around it). */
export function isOnTop(el: Element): boolean {
  if (!hasLayout() || typeof document.elementFromPoint !== 'function') {
    return true;
  }
  if (!onScreen(el)) {
    return false;
  }
  const point = centerOf(el);
  const hit = document.elementFromPoint(point.x, point.y);
  if (hit === null) {
    return false;
  }
  if (hit === el || el.contains(hit)) {
    return true;
  }
  if (hit.contains(el)) {
    // A scrolling non-control ancestor returned by `elementFromPoint` at `el`'s own center means
    // the point landed on the ancestor's scrollbar track (classic or overlay), not on `el`.
    return !(isScrollableContainer(hit) && !isControl(hit));
  }
  return false;
}


/**
 * How the allow-list and the report name an element: its `data-testid` or `id`, else where it is
 * (`parent-testid > tag.class`), stable across runs where a text (a day of the month) is not.
 */
export function locatorOf(el: Element): string {
  const own = objectNameOf(el);
  if (own !== '') {
    return own;
  }
  const home = el.parentElement?.closest('[data-testid]');
  const first = typeof el.className === 'string' ? el.className.trim().split(/\s+/)[0] : '';
  const shape = `${el.localName}${first ? `.${first}` : ''}`;
  return home ? `${objectNameOf(home)} > ${shape}` : shape;
}

// ---- Overlays ----------------------------------------------------------------------------------

/** What `uiState().openPopups` lists: the windows that take the focus. */
export const POPUPS =
  '[role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"], dialog[open]';

/**
 * A static preview that opens in place (`Popover`/`Menu` with `strategy="inline"` carry
 * `data-placement="inline"`, an inline `TooltipBubble` the class `b-tooltip--inline`, as the
 * component gallery draws them) is part of the page's flow, not a window over it: it is no popup to
 * clip.
 */
const NOT_INLINE_PREVIEW = ':not([data-placement="inline"]):not(.b-tooltip--inline)';

/** The menus, popovers and tooltips whose geometry the layout probe checks. */
export const POPUP_HEALTH_SELECTOR = [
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
]
  .map((selector) => `${selector}${NOT_INLINE_PREVIEW}`)
  .join(', ');

/** The controls inside a popup that a user presses. */
export const POPUP_ACTION_SELECTOR =
  'button:not([disabled]), [role="menuitem"]:not([aria-disabled="true"]), [role="option"]:not([aria-disabled="true"]), a[href], input:not([disabled]), select:not([disabled])';

/** Everything that opens over the page and gives the focus back when it closes. */
export const OVERLAY_SELECTOR = `${POPUPS}, ${POPUP_HEALTH_SELECTOR}`;
