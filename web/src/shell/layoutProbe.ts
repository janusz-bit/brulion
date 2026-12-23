/**
 * The layout-health probe (docs/TAURI.md "Layout-health probe"): one function that the desktop
 * remote control (`uiState().layoutHealth`, through `ipcDomBridge.ts`) and the Android sweep
 * (`window.__BRULION_QA_COVERAGE__.layoutProbe()` over CDP) both call, so the two platforms judge
 * the screen by the same rules.
 *
 * Besides the geometry the old probes had (horizontal overflow, render error, clipped popups) it
 * measures what DESIGN.md's "Do's and Don'ts" ask of every screen, each as a finding that names
 * the rule:
 *
 *  - `contrast`    — text ≥ 4.5:1, large text ≥ 3:1 (the background is resolved through the
 *                    transparent ancestors; what cannot be resolved is counted, never passed);
 *  - `target-size` — an interactive target under the touch-target size at phone width
 *                    (`data-mobile-shell="true"`): the box it is drawn in, or else the area a hit
 *                    test finds it on; a control under an open window is not judged, and one whose
 *                    area a scroll brings into view is judged there (`checks.targets.cut`);
 *  - `focus-lost`  — the focus did not come back when an overlay closed (`focusReturnTracker.ts`);
 *  - `hover-only`  — a control a stylesheet shows on `:hover` alone, on a screen without hover;
 *  - `placeholder` — visible text that still holds a `{placeholder}`.
 *
 * The probe only reads the page, as `find` and `__BRULION_QA_COVERAGE__` already do; text of
 * secret fields never leaves it (`isSecret`).
 */

import {
  centerOf,
  collapse,
  CONTROL_ROLES,
  hasLayout,
  isOnTop,
  isSecret,
  isShown,
  locatorOf,
  objectNameOf,
  onScreen,
  POPUP_ACTION_SELECTOR,
  POPUP_HEALTH_SELECTOR,
  POPUPS,
  roleOf,
  textOf,
  typeOf,
  windowSize,
} from './domItems';
import {
  focusFindingsSince,
  focusTrackingStats,
  startFocusTracking,
  type FocusTrackingStats,
} from './focusReturnTracker';
import {
  compositeOver,
  contrastRatio,
  contrastThreshold,
  DESIGN_LARGE_TEXT_CONTRAST,
  DESIGN_TEXT_CONTRAST,
  DESIGN_TOUCH_TARGET_PX,
  findPlaceholders,
  isLargeText,
  parseCssColor,
  splitSelectorList,
  stripHover,
  targetTooSmall,
  type Rgba,
} from './layoutMetrics';
import { clipsAround, cutTo, meetsAt, type Area, type Clip } from './scrollReach';

export { focusFindingsSince, startFocusTracking };

export type FindingKind = 'contrast' | 'target-size' | 'focus-lost' | 'hover-only' | 'placeholder';

/** The rule each kind of finding is judged by (named in the report and in the allow-list). */
export const FINDING_RULES: Readonly<Record<FindingKind, string>> = {
  contrast: "DESIGN.md Do's and Don'ts: keep text ≥ 4.5:1, large text ≥ 3:1",
  'target-size': "DESIGN.md Do's and Don'ts: touch targets ≥ 44 px",
  'focus-lost': "DESIGN.md Do's and Don'ts: the focus ring visible on every control (the focus comes back)",
  'hover-only':
    'DESIGN.md Folds: a control shown on hover alone is undiscoverable by sight; touch has no hover',
  placeholder: 'docs/UI-COPY.md: every {placeholder} is filled before the text is shown',
};

export interface LayoutFinding {
  kind: FindingKind;
  rule: string;
  objectName: string;
  role: string;
  /** At most 60 characters, NFC; "•••" for a secret field. */
  text: string;
  theme: string;
  language: string;
  detail: Record<string, number | string | boolean>;
  /** Focus findings only: the tracker's sequence number. */
  seq?: number;
}

export interface LayoutProbeOptions {
  /** The most text elements the contrast check measures (default 2000). */
  maxTextElements?: number;
  /**
   * The longest the whole probe may run (default 250 ms); the contrast check stops there. The
   * target check has as long again, so that a long contrast scan does not cut it to nothing.
   */
  budgetMs?: number;
  /** The most findings of each kind kept (default 200). */
  maxFindingsPerKind?: number;
}

export interface PopupHealth {
  objectName: string;
  role: string;
  placement: string | null;
  rect: { left: number; top: number; right: number; bottom: number; width: number; height: number };
  clippedEdges: string[];
  obscuredItems: string[];
  /** Fixed chrome (the status bar, the phone's pill) drawn over the popup. */
  coveredBy: string[];
  /** Scrolling or clipping ancestors that cut the popup off. */
  clippedByAncestors: string[];
}

export interface LayoutHealth {
  scrollWidth: number;
  clientWidth: number;
  overflow: boolean;
  /** Up to five elements reaching past the right edge when the page overflows. */
  overflowing: Array<{ tag: string; testid: string | null; cls: string; right: number; width: number }>;
  renderError: string | null;
  bodyLength: number;
  popups: PopupHealth[];
  clippedPopups: PopupHealth[];
  findings: LayoutFinding[];
  thresholds: {
    textContrast: number;
    largeTextContrast: number;
    touchTargetPx: number;
    touchTargetSource: 'token' | 'design-md';
  };
  checks: {
    contrast: {
      scanned: number;
      unmeasured: number;
      unmeasuredReasons: Record<string, number>;
      truncated: boolean;
    };
    targets: TargetsCheck | { skipped: string };
    hoverOnly:
      | { mode: 'touch-device' | 'phone-shell'; rules: number; scanned: number; unreadableSheets: number }
      | { skipped: string };
    placeholders: { scanned: number };
    focusReturn: FocusTrackingStats;
  };
  probeMs: number;
}

/** What the target check measured; the names are the findings' own (`objectName`, `text`). */
export interface TargetsCheck {
  scanned: number;
  truncated: boolean;
  /** Controls drawn under the target size that pass: a hit test finds them on an area of that size. */
  byArea: TargetName[];
  /**
   * Controls drawn under the target size that were not judged: a part of their area is past the edge
   * of a scrolling area or under a bar over it, and a scroll brings it into view. Read again there.
   */
  cut: TargetName[];
}

export interface TargetName {
  objectName: string;
  text: string;
}

// ---- Helpers -------------------------------------------------------------------------------------

const POPUP_TOLERANCE_PX = 2;
/** Fixed bars that sit over the page: a popup under one of them is cut off (DESIGN.md "one bar"). */
const CHROME_SELECTOR = '[data-testid="status-bar"], [data-testid="mobile-pill"]';
const SKIPPED_TEXT_TAGS = new Set(['script', 'style', 'noscript', 'template', 'textarea', 'title']);
/** Text the user wrote (or an agent did): never judged as the app's own copy. */
const USER_TEXT_SELECTOR =
  '[contenteditable], textarea, pre, code, kbd, [data-block-id], .block-text, [data-user-text]';
const INTERACTIVE_SELECTOR = [
  'button',
  'a[href]',
  'input:not([type="hidden"])',
  'select',
  'textarea',
  'summary',
  ...Array.from(CONTROL_ROLES, (role) => `[role="${role}"]`),
].join(', ');
const NOT_ENABLED_SELECTOR = ':disabled, [aria-disabled="true"], [inert]';
const MAX_TEXT = 60;

function now(): number {
  return typeof performance !== 'undefined' ? performance.now() : Date.now();
}

function clip(text: string): string {
  const flat = collapse(text);
  return flat.length > MAX_TEXT ? `${flat.slice(0, MAX_TEXT - 1)}…` : flat;
}

function textFor(el: Element): string {
  return isSecret(el) ? '•••' : clip(textOf(el));
}

function round(value: number, digits = 2): number {
  const factor = 10 ** digits;
  return Math.round(value * factor) / factor;
}

interface Context {
  theme: string;
  language: string;
  perKind: number;
  findings: LayoutFinding[];
  counts: Record<FindingKind, number>;
}

function addFinding(
  ctx: Context,
  kind: FindingKind,
  el: Element,
  detail: LayoutFinding['detail'],
  text?: string,
): boolean {
  ctx.counts[kind] += 1;
  if (ctx.counts[kind] > ctx.perKind) {
    return false;
  }
  ctx.findings.push({
    kind,
    rule: FINDING_RULES[kind],
    objectName: locatorOf(el),
    role: roleOf(el) || el.localName,
    text: text ?? textFor(el),
    theme: ctx.theme,
    language: ctx.language,
    detail,
  });
  return true;
}

function isPhoneShell(): boolean {
  return document.documentElement.getAttribute('data-mobile-shell') === 'true';
}

function canHover(): boolean {
  return typeof window.matchMedia !== 'function' || !window.matchMedia('(hover: none)').matches;
}

// ---- Contrast ------------------------------------------------------------------------------------

type Backdrop = { color: Rgba } | { reason: string };

function blockerOf(style: CSSStyleDeclaration): string | null {
  const none = (value: string): boolean => value === '' || value === 'none';
  if (!none(style.getPropertyValue('background-image'))) {
    return 'background image';
  }
  if (!none(style.getPropertyValue('filter'))) {
    return 'filter';
  }
  if (
    !none(style.getPropertyValue('backdrop-filter')) ||
    !none(style.getPropertyValue('-webkit-backdrop-filter'))
  ) {
    return 'backdrop filter';
  }
  const blend = style.getPropertyValue('mix-blend-mode');
  if (blend !== '' && blend !== 'normal') {
    return 'blend mode';
  }
  if (
    style.getPropertyValue('background-clip') === 'text' ||
    style.getPropertyValue('-webkit-background-clip') === 'text'
  ) {
    return 'background clip text';
  }
  return null;
}

/** A computed background colour; an engine that computes none for an unstyled element has none. */
function backgroundOf(style: CSSStyleDeclaration): Rgba | null {
  return style.backgroundColor === '' ? { r: 0, g: 0, b: 0, a: 0 } : parseCssColor(style.backgroundColor);
}

/**
 * What is painted behind an element's text: its own background over its ancestors', until one is
 * opaque. A gradient, an image, a filter or a blend on the way cannot be measured: the answer is
 * then the reason, and the sample is counted as unmeasured — never passed.
 */
function backdropOf(start: Element, memo: Map<Element, Backdrop>): Backdrop {
  const chain: Element[] = [];
  let base: Backdrop | null = null;
  for (let node: Element | null = start; node; node = node.parentElement) {
    const known = memo.get(node);
    if (known) {
      base = known;
      break;
    }
    chain.push(node);
    const style = window.getComputedStyle(node);
    const blocker = blockerOf(style);
    if (blocker) {
      base = { reason: blocker };
      memo.set(node, base);
      chain.pop();
      break;
    }
    const own = backgroundOf(style);
    if (own === null) {
      base = { reason: 'colour format' };
      memo.set(node, base);
      chain.pop();
      break;
    }
    if (own.a >= 1) {
      base = { color: own };
      memo.set(node, base);
      chain.pop();
      break;
    }
  }
  let result: Backdrop = base ?? { reason: 'no opaque background' };
  for (let i = chain.length - 1; i >= 0; i -= 1) {
    const node = chain[i]!;
    const own = backgroundOf(window.getComputedStyle(node))!;
    if ('reason' in result) {
      // The layer under this one is unknown: so is the result.
    } else if (own.a > 0) {
      result = { color: compositeOver(own, { ...result.color, a: 1 }) };
    }
    memo.set(node, result);
  }
  return result;
}

function opacityOf(el: Element, memo: Map<Element, number>): number {
  const chain: Element[] = [];
  let value = 1;
  for (let node: Element | null = el; node; node = node.parentElement) {
    const known = memo.get(node);
    if (known !== undefined) {
      value = known;
      break;
    }
    chain.push(node);
  }
  for (let i = chain.length - 1; i >= 0; i -= 1) {
    const own = Number.parseFloat(window.getComputedStyle(chain[i]!).opacity);
    value *= Number.isFinite(own) ? own : 1;
    memo.set(chain[i]!, value);
  }
  return value;
}

function fontWeightOf(style: CSSStyleDeclaration): number {
  const raw = style.fontWeight;
  if (raw === 'bold') {
    return 700;
  }
  const value = Number.parseInt(raw, 10);
  return Number.isFinite(value) ? value : 400;
}

function textParents(root: Node): Element[] {
  const parents = new Set<Element>();
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const parent = node.parentElement;
    if (!parent || parents.has(parent) || (node.nodeValue ?? '').trim() === '') {
      continue;
    }
    if (SKIPPED_TEXT_TAGS.has(parent.localName) || parent.closest('svg, canvas') !== null) {
      continue;
    }
    parents.add(parent);
  }
  return Array.from(parents);
}

/** Whether a single element itself applies the `.sr-only` visual-clipping recipe. */
function isSelfVisuallyHidden(el: Element): boolean {
  const style = window.getComputedStyle(el);
  const clip = style.getPropertyValue('clip').trim();
  const clipPath = style.getPropertyValue('clip-path').replace(/\s+/g, '');
  const clipsAll =
    /^rect\(\s*0(?:px)?(?:\s*,\s*|\s+)0(?:px)?(?:\s*,\s*|\s+)0(?:px)?(?:\s*,\s*|\s+)0(?:px)?\s*\)$/.test(
      clip,
    ) || /^inset\((?:50|100)%\)$/.test(clipPath);
  const clipped = style.overflow === 'hidden' || style.overflowX === 'hidden';
  if (hasLayout()) {
    const rect = el.getBoundingClientRect();
    if (rect.width <= 1 && rect.height <= 1 && (clipsAll || clipped)) {
      return true;
    }
  }
  return clipsAll && style.position === 'absolute';
}

/**
 * Whether an element (or any ancestor, e.g. `<table class="sr-only">` wrapping `<th>`/`<td>`) is
 * only there for a screen reader: the `.sr-only` recipe (a 1×1 box that clips its content with
 * `clip: rect(0, 0, 0, 0)` / `rect(0 0 0 0)` or `clip-path: inset(50%)`, or that is merely 1×1 with
 * `overflow: hidden`). Nobody sees its text, so no colour or size of it can be a finding.
 */
function isVisuallyHidden(el: Element, memo: Map<Element, boolean>): boolean {
  const chain: Element[] = [];
  let hidden = false;
  for (
    let node: Element | null = el;
    node && node !== document.documentElement;
    node = node.parentElement
  ) {
    const known = memo.get(node);
    if (known !== undefined) {
      hidden = known;
      break;
    }
    chain.push(node);
    if (isSelfVisuallyHidden(node)) {
      hidden = true;
      break;
    }
  }
  for (const node of chain) {
    memo.set(node, hidden);
  }
  return hidden;
}

/** `isShown`, and not inside screen-reader-only content (`isVisuallyHidden`). */
function isSeen(el: Element, visuallyHidden: Map<Element, boolean>): boolean {
  return isShown(el) && !isVisuallyHidden(el, visuallyHidden);
}

function inWindow(el: Element): boolean {
  if (!hasLayout()) {
    return true;
  }
  const rect = el.getBoundingClientRect();
  const size = windowSize();
  return rect.right > 0 && rect.bottom > 0 && rect.left < size.width && rect.top < size.height;
}

/** The elements under a running CSS animation or transition: what is drawn there is mid-change. */
function animatingTargets(): Element[] {
  if (typeof document.getAnimations !== 'function') {
    return [];
  }
  const targets: Element[] = [];
  for (const animation of document.getAnimations()) {
    const target = (animation.effect as { target?: Element | null } | null)?.target;
    if (animation.playState === 'running' && target instanceof Element) {
      targets.push(target);
    }
  }
  return targets;
}

function checkContrast(
  ctx: Context,
  startedAt: number,
  maxElements: number,
  budgetMs: number,
): LayoutHealth['checks']['contrast'] {
  const result: LayoutHealth['checks']['contrast'] = {
    scanned: 0,
    unmeasured: 0,
    unmeasuredReasons: {},
    truncated: false,
  };
  const backdrops = new Map<Element, Backdrop>();
  const opacities = new Map<Element, number>();
  const visuallyHidden = new Map<Element, boolean>();
  const animating = animatingTargets();
  const unmeasured = (reason: string): void => {
    result.unmeasured += 1;
    result.unmeasuredReasons[reason] = (result.unmeasuredReasons[reason] ?? 0) + 1;
  };
  for (const el of textParents(document.body)) {
    if (el.closest(NOT_ENABLED_SELECTOR) !== null || !isSeen(el, visuallyHidden) || !inWindow(el)) {
      continue;
    }
    if (result.scanned >= maxElements || (result.scanned % 25 === 0 && now() - startedAt > budgetMs)) {
      result.truncated = true;
      break;
    }
    result.scanned += 1;
    if (animating.some((target) => target.contains(el))) {
      // A menu fading in is not the colour it comes to rest in.
      unmeasured('animating');
      continue;
    }
    const style = window.getComputedStyle(el);
    const fg = parseCssColor(style.color);
    if (fg === null) {
      unmeasured('colour format');
      continue;
    }
    const alpha = fg.a * opacityOf(el, opacities);
    if (alpha < 0.05) {
      unmeasured('transparent text');
      continue;
    }
    const backdrop = backdropOf(el, backdrops);
    if ('reason' in backdrop) {
      unmeasured(backdrop.reason);
      continue;
    }
    const bg = backdrop.color;
    const solid = compositeOver({ ...fg, a: alpha }, { ...bg, a: 1 });
    const ratio = contrastRatio(solid, bg);
    const fontSize = Number.parseFloat(style.fontSize);
    const large = isLargeText(Number.isFinite(fontSize) ? fontSize : 16, fontWeightOf(style));
    const threshold = contrastThreshold(large);
    if (ratio < threshold) {
      addFinding(ctx, 'contrast', el, {
        ratio: round(ratio),
        threshold,
        large,
        fontSizePx: Number.isFinite(fontSize) ? round(fontSize, 1) : 0,
        fg: `${Math.round(solid.r)} ${Math.round(solid.g)} ${Math.round(solid.b)}`,
        bg: `${Math.round(bg.r)} ${Math.round(bg.g)} ${Math.round(bg.b)}`,
      });
    }
  }
  return result;
}

// ---- Touch targets -------------------------------------------------------------------------------

function touchTargetPx(): { px: number; source: 'token' | 'design-md' } {
  const token = window
    .getComputedStyle(document.documentElement)
    .getPropertyValue('--brulion-touch-target')
    .trim();
  const match = /^(\d+(?:\.\d+)?)px$/.exec(token);
  return match
    ? { px: Number.parseFloat(match[1]!), source: 'token' }
    : { px: DESIGN_TOUCH_TARGET_PX, source: 'design-md' };
}

const INLINE_PROSE_CONTROL_SELECTOR =
  'button.inline-link, button.inline-tag, button.inline-footnote-ref, .m9b-macro-chip';
const PROSE_HOST_SELECTOR = '.block-text, .task-row__text, p, li, blockquote, td, th, h1, h2, h3, h4, h5, h6';

function hasSurroundingText(container: Element, target: Element): boolean {
  const walker = document.createTreeWalker(container, NodeFilter.SHOW_TEXT);
  let node: Node | null = walker.nextNode();
  while (node) {
    if (!target.contains(node) && (node.nodeValue ?? '').trim() !== '') {
      return true;
    }
    node = walker.nextNode();
  }
  return false;
}

/** A link or inline Markdown control in prose is exempt from the target size (WCAG 2.5.8 "inline"). */
function isInlineLink(el: Element): boolean {
  if (el.localName === 'a') {
    const parent = el.parentElement;
    if (!parent) {
      return false;
    }
    for (const node of parent.childNodes) {
      if (node.nodeType === Node.TEXT_NODE && (node.nodeValue ?? '').trim() !== '') {
        return true;
      }
    }
    return false;
  }
  if (!el.matches(INLINE_PROSE_CONTROL_SELECTOR)) {
    return false;
  }
  const proseHost = el.closest(PROSE_HOST_SELECTOR);
  if (!proseHost) {
    return false;
  }
  // Inside an outliner block or task text, inline links/tags/footnotes/macros are constrained by
  // the prose line-height (WCAG 2.5.8 "inline"); in generic containers require surrounding text.
  if (proseHost.matches('.block-text, .task-row__text')) {
    return true;
  }
  return hasSurroundingText(proseHost, el);
}

/** What a finger meets: a checkbox's label, not the box inside it. */
function targetElement(el: Element): Element {
  if (el instanceof HTMLInputElement && ['checkbox', 'radio', 'file'].includes(el.type)) {
    const label = el.labels?.[0] ?? el.closest('label');
    if (label) {
      const own = el.getBoundingClientRect();
      const around = label.getBoundingClientRect();
      if (around.width * around.height > own.width * own.height) {
        return label;
      }
    }
  }
  return el;
}

/** The box, widened around its middle to at least `px` in each direction. */
function claimedArea(box: DOMRect, px: number): Area {
  const x = box.left + box.width / 2;
  const y = box.top + box.height / 2;
  const halfWidth = Math.max(box.width, px) / 2;
  const halfHeight = Math.max(box.height, px) / 2;
  return { left: x - halfWidth, top: y - halfHeight, right: x + halfWidth, bottom: y + halfHeight };
}

/**
 * How much smaller the press draws a control now (`--brulion-press-scale`, or a step on the way to
 * it), 1 for one that is not pressed or that any other transform changes.
 */
function pressScale(target: Element): number {
  if (!target.matches(':active')) {
    return 1;
  }
  const least = Number.parseFloat(
    window.getComputedStyle(document.documentElement).getPropertyValue('--brulion-press-scale'),
  );
  const parts = /^matrix\(([^)]+)\)$/
    .exec(window.getComputedStyle(target).transform)?.[1]
    ?.split(',')
    .map(Number);
  const [a = 1, b, c, d] = parts ?? [];
  return b === 0 && c === 0 && a === d && a < 1 && a >= least - 0.001 ? a : 1;
}

/** The size a control is judged by: its box, without what a press takes from it. */
function judgedSize(target: Element, box: DOMRect): { width: number; height: number } {
  const scale = pressScale(target);
  return { width: box.width / scale, height: box.height / scale };
}

/** One control as a finger meets it; what is read from the page is read once. */
interface TouchTarget {
  el: Element;
  target: Element;
  box: DOMRect;
  size: { width: number; height: number };
  /** Under the target size either way. */
  small: boolean;
  /** An open window lies over it (`isUnderOverlay`). */
  covered?: boolean;
  /** How a hit test finds it on an area of the target size (`fingerAreas`). */
  areas?: FingerAreas;
  /** What cuts it off (`clipsOf`). */
  clips?: Clip[];
}

interface FingerAreas {
  /** The areas that are its own. */
  owned: Area[];
  /** Those of which a part is hidden, as much as is in view being its own (`scrollReach.ts`). */
  cut: Area[];
}

function contains(rect: DOMRect, x: number, y: number): boolean {
  return x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom;
}

/**
 * Whether what a hit test found at (x, y) belongs to the open window `overlay`, which does not hold
 * the control: the window itself, or the scrim it brings (the element around it, or the one just
 * before it that is hidden from assistive technology).
 */
function liesOver(overlay: Element, hit: Element, control: Element, x: number, y: number): boolean {
  if (overlay.contains(control)) {
    return false;
  }
  if (overlay.contains(hit)) {
    // (Not what only spills out of it, such as an enlarged area of one of its controls.)
    return contains(overlay.getBoundingClientRect(), x, y);
  }
  return (
    !hit.contains(control) &&
    (hit === overlay.parentElement ||
      (hit === overlay.previousElementSibling && hit.getAttribute('aria-hidden') === 'true'))
  );
}

/**
 * Whether only open windows (what `uiState().openPopups` lists) lie over the control, at its middle
 * and the middles of its edges: then no finger is meant to reach it. Anything else over it — another
 * control, its enlarged area, the phone's pill — leaves it to be judged.
 */
function isUnderOverlay(item: TouchTarget, overlays: readonly Element[]): boolean {
  if (item.covered !== undefined) {
    return item.covered;
  }
  const { box, target } = item;
  const x = box.left + box.width / 2;
  const y = box.top + box.height / 2;
  let hits = 0;
  item.covered =
    overlays.length > 0 &&
    [
      [x, y],
      [box.left + 1, y],
      [box.right - 1, y],
      [x, box.top + 1],
      [x, box.bottom - 1],
    ].every(([column, row]) => {
      const hit = document.elementFromPoint(column!, row!);
      if (hit === null) {
        return true;
      }
      hits += 1;
      return !target.contains(hit) && overlays.some((o) => liesOver(o, hit, target, column!, row!));
    }) &&
    hits > 0;
  return item.covered;
}

/**
 * The points tested along one side of an area: its two ends and, around its middle, the `px` in
 * whole pixels (engines hit-test those).
 */
function pointsAlong(from: number, to: number, px: number): number[] {
  const middle = (from + to) / 2;
  return [
    ...new Set([
      Math.ceil(from),
      Math.ceil(middle - px / 2),
      Math.floor(middle),
      Math.floor(middle + px / 2) - 1,
      Math.floor(to) - 1,
    ]),
  ];
}

function clipsOf(item: TouchTarget): Clip[] {
  item.clips ??= clipsAround(item.target);
  return item.clips;
}

/**
 * The areas a control drawn under `px` is found on by a hit test (its padding or `::after`): the
 * one centred on it, and the one grown upwards only from its bottom edge (a control at the bottom
 * of its line, with text under it).
 */
function fingerAreas(item: TouchTarget, px: number): FingerAreas {
  if (item.areas !== undefined) {
    return item.areas;
  }
  const centred = claimedArea(item.box, px);
  const areas = [centred];
  if (item.box.height < px) {
    areas.push({ ...centred, top: item.box.bottom - px, bottom: item.box.bottom });
  }
  item.areas = { owned: [], cut: [] };
  for (const area of areas) {
    const columns = pointsAlong(area.left, area.right, px);
    const rows = pointsAlong(area.top, area.bottom, px);
    const met = meetsAt(
      item.target,
      clipsOf(item),
      columns.flatMap((x) => rows.map((y) => ({ x, y }))),
    );
    if (met !== 'no') {
      item.areas[met === 'whole' ? 'owned' : 'cut'].push(area);
    }
  }
  return item.areas;
}

/**
 * The area a control takes: its box, or around it what it needs and (if it has it) owns, without
 * what the edge of a scrolling area cuts off.
 */
function areaOf(item: TouchTarget, px: number): Area {
  if (!item.small) {
    return cutTo(clipsOf(item), item.box);
  }
  const { owned, cut } = fingerAreas(item, px);
  return cutTo(clipsOf(item), owned[0] ?? cut[0] ?? claimedArea(item.box, px));
}

/**
 * Whether a control drawn under `px` still gives a finger that much: it owns such an area
 * (`fingerAreas`) into which no other control's area reaches — two targets never share one.
 */
function hasHitArea(
  item: TouchTarget,
  px: number,
  all: readonly TouchTarget[],
  overlays: readonly Element[],
): boolean {
  return fingerAreas(item, px).owned.some((area) =>
    all.every((other) => {
      if (item.target.contains(other.target) || other.target.contains(item.target)) {
        return true;
      }
      // (No hit test for one whose area cannot come near.)
      if (
        other.box.right + px < area.left ||
        other.box.left - px > area.right ||
        other.box.bottom + px < area.top ||
        other.box.top - px > area.bottom
      ) {
        return true;
      }
      const theirs = areaOf(other, px);
      const shared =
        Math.min(area.right, theirs.right) - Math.max(area.left, theirs.left) > 1 &&
        Math.min(area.bottom, theirs.bottom) - Math.max(area.top, theirs.top) > 1;
      return !shared || isUnderOverlay(other, overlays);
    }),
  );
}

function checkTargets(ctx: Context, budgetMs: number): TargetsCheck {
  const startedAt = now();
  const { px } = touchTargetPx();
  const visuallyHidden = new Map<Element, boolean>();
  const controls: TouchTarget[] = Array.from(document.querySelectorAll(INTERACTIVE_SELECTOR))
    .filter(
      (el) =>
        el.closest(NOT_ENABLED_SELECTOR) === null &&
        isSeen(el, visuallyHidden) &&
        onScreen(el) &&
        window.getComputedStyle(el).pointerEvents !== 'none' &&
        !isInlineLink(el),
    )
    .map((el) => {
      const target = targetElement(el);
      const box = target.getBoundingClientRect();
      const size = judgedSize(target, box);
      return { el, target, box, size, small: targetTooSmall(size.width, size.height, px) };
    });
  const hitTests = hasLayout() && typeof document.elementFromPoint === 'function';
  const overlays = hitTests ? Array.from(document.querySelectorAll(POPUPS)).filter(isShown) : [];
  const result: TargetsCheck = { scanned: 0, truncated: false, byArea: [], cut: [] };
  const name = ({ el }: TouchTarget): TargetName => ({ objectName: locatorOf(el), text: textFor(el) });
  for (const item of controls) {
    if (result.scanned % 25 === 0 && now() - startedAt > budgetMs) {
      result.truncated = true;
      break;
    }
    result.scanned += 1;
    if (!item.small || (hitTests && isUnderOverlay(item, overlays))) {
      continue;
    }
    if (hitTests && hasHitArea(item, px, controls, overlays)) {
      result.byArea.push(name(item));
      continue;
    }
    if (hitTests) {
      const { owned, cut } = fingerAreas(item, px);
      if (owned.length === 0 && cut.length > 0) {
        result.cut.push(name(item));
        continue;
      }
    }
    addFinding(ctx, 'target-size', item.el, {
      width: round(item.size.width, 1),
      height: round(item.size.height, 1),
      min: px,
    });
  }
  return result;
}

// ---- Hover-only controls -------------------------------------------------------------------------

interface HoverReveal {
  selector: string;
  rule: string;
}

function mediaApplies(condition: string, simulateTouch: boolean): boolean {
  if (simulateTouch) {
    // A desktop window at phone width keeps its mouse: judge as the phone would.
    if (/\b(?:any-)?hover:\s*hover\b|\bpointer:\s*fine\b/.test(condition)) {
      return false;
    }
    if (/\bhover:\s*none\b|\bpointer:\s*coarse\b/.test(condition)) {
      return true;
    }
  }
  try {
    return typeof window.matchMedia !== 'function' || window.matchMedia(condition).matches;
  } catch {
    return true;
  }
}

function supportsApplies(condition: string): boolean {
  try {
    return typeof CSS === 'undefined' || typeof CSS.supports !== 'function' || CSS.supports(condition);
  } catch {
    return true;
  }
}

function revealsOnHover(style: CSSStyleDeclaration): boolean {
  const opacity = style.getPropertyValue('opacity');
  if (opacity !== '' && Number.parseFloat(opacity) > 0) {
    return true;
  }
  const visibility = style.getPropertyValue('visibility');
  if (visibility === 'visible') {
    return true;
  }
  const display = style.getPropertyValue('display');
  return display !== '' && display !== 'none';
}

function collectHoverReveals(
  rules: CSSRuleList,
  simulateTouch: boolean,
  out: HoverReveal[],
): void {
  for (const rule of Array.from(rules)) {
    const any = rule as CSSRule & {
      selectorText?: string;
      style?: CSSStyleDeclaration;
      cssRules?: CSSRuleList;
      media?: { mediaText: string };
      conditionText?: string;
    };
    if (typeof any.selectorText === 'string' && any.style) {
      if (!any.selectorText.includes(':hover') || !revealsOnHover(any.style)) {
        continue;
      }
      for (const part of splitSelectorList(any.selectorText)) {
        const stripped = stripHover(part);
        if (stripped !== null) {
          out.push({ selector: stripped, rule: part });
        }
      }
    } else if (any.cssRules) {
      const name = rule.constructor?.name ?? '';
      if (any.media && !mediaApplies(any.media.mediaText, simulateTouch)) {
        continue;
      }
      if (name === 'CSSSupportsRule' && !supportsApplies(any.conditionText ?? '')) {
        continue;
      }
      collectHoverReveals(any.cssRules, simulateTouch, out);
    }
  }
}

/** Opacity and visibility of an element at rest, `null` when it is not hidden by either. */
function hiddenAtRest(el: Element, opacities: Map<Element, number>): string | null {
  const style = window.getComputedStyle(el);
  if (style.display === 'none') {
    return 'display';
  }
  if (style.visibility === 'hidden' || style.visibility === 'collapse') {
    return 'visibility';
  }
  return opacityOf(el, opacities) < 0.1 ? 'opacity' : null;
}

function checkHoverOnly(ctx: Context): LayoutHealth['checks']['hoverOnly'] {
  const phone = isPhoneShell();
  const touch = !canHover();
  if (!phone && !touch) {
    return { skipped: 'pointer can hover' };
  }
  const reveals: HoverReveal[] = [];
  let unreadable = 0;
  const sheets: CSSStyleSheet[] = [
    ...Array.from(document.styleSheets),
    ...(document.adoptedStyleSheets ?? []),
  ];
  for (const sheet of sheets) {
    try {
      collectHoverReveals(sheet.cssRules, phone && !touch, reveals);
    } catch {
      unreadable += 1;
    }
  }
  const opacities = new Map<Element, number>();
  const reported = new Set<Element>();
  let scanned = 0;
  for (const { selector, rule } of reveals) {
    let subjects: NodeListOf<Element>;
    try {
      subjects = document.querySelectorAll(selector);
    } catch {
      continue;
    }
    for (const subject of subjects) {
      scanned += 1;
      const how = hiddenAtRest(subject, opacities);
      if (how === null || (subject.parentElement && !isShown(subject.parentElement))) {
        // Shown at rest, or hidden by what it is in (a closed menu): hover is not the way in.
        continue;
      }
      const controls = subject.matches(INTERACTIVE_SELECTOR)
        ? [subject]
        : Array.from(subject.querySelectorAll(INTERACTIVE_SELECTOR));
      for (const control of controls) {
        if (reported.has(control) || control.closest(NOT_ENABLED_SELECTOR) !== null) {
          continue;
        }
        reported.add(control);
        addFinding(ctx, 'hover-only', control, {
          hiddenBy: how,
          revealedBy: clip(rule),
        });
      }
    }
  }
  return {
    mode: touch ? 'touch-device' : 'phone-shell',
    rules: reveals.length,
    scanned,
    unreadableSheets: unreadable,
  };
}

// ---- Placeholders --------------------------------------------------------------------------------

const PLACEHOLDER_ATTRIBUTES = ['aria-label', 'title', 'placeholder', 'alt'];

function checkPlaceholders(ctx: Context): { scanned: number } {
  let scanned = 0;
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const value = node.nodeValue ?? '';
    const parent = node.parentElement;
    if (!parent || !value.includes('{') || SKIPPED_TEXT_TAGS.has(parent.localName)) {
      continue;
    }
    scanned += 1;
    if (parent.closest(USER_TEXT_SELECTOR) !== null || !isShown(parent)) {
      continue;
    }
    for (const name of findPlaceholders(value)) {
      addFinding(ctx, 'placeholder', parent, { placeholder: name, in: 'text' }, clip(value));
    }
  }
  const attribute = PLACEHOLDER_ATTRIBUTES.map((name) => `[${name}*="{"]`).join(', ');
  for (const el of document.querySelectorAll(attribute)) {
    if (el.closest(USER_TEXT_SELECTOR) !== null) {
      continue;
    }
    for (const name of PLACEHOLDER_ATTRIBUTES) {
      const value = el.getAttribute(name) ?? '';
      scanned += 1;
      for (const placeholder of findPlaceholders(value)) {
        addFinding(ctx, 'placeholder', el, { placeholder, in: name }, clip(value));
      }
    }
  }
  return { scanned };
}

// ---- Popups --------------------------------------------------------------------------------------

interface Box {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

function intersection(a: Box, b: Box): Box | null {
  const box = {
    left: Math.max(a.left, b.left),
    top: Math.max(a.top, b.top),
    right: Math.min(a.right, b.right),
    bottom: Math.min(a.bottom, b.bottom),
  };
  return box.right - box.left > POPUP_TOLERANCE_PX && box.bottom - box.top > POPUP_TOLERANCE_PX
    ? box
    : null;
}

/** The fixed bars (status bar, phone pill) that are drawn over a box: it is cut off under them. */
export function chromeOver(rect: Box): string[] {
  if (typeof document.elementFromPoint !== 'function') {
    return [];
  }
  const out: string[] = [];
  for (const chrome of document.querySelectorAll(CHROME_SELECTOR)) {
    if (!isShown(chrome)) {
      continue;
    }
    const overlap = intersection(rect, chrome.getBoundingClientRect());
    if (!overlap) {
      continue;
    }
    const hit = document.elementFromPoint(
      (overlap.left + overlap.right) / 2,
      (overlap.top + overlap.bottom) / 2,
    );
    if (hit && chrome.contains(hit)) {
      out.push(objectNameOf(chrome) || chrome.localName);
    }
  }
  return out;
}

/** The ancestors whose scrolling or clipping area cuts a popup off. */
export function clippingAncestors(el: Element, rect: Box): string[] {
  const position = window.getComputedStyle(el).position;
  if (position === 'fixed') {
    return [];
  }
  const stop = position === 'absolute' ? ((el as HTMLElement).offsetParent ?? null) : null;
  const out: string[] = [];
  for (let node = el.parentElement; node; node = node.parentElement) {
    if (node === document.body || node === document.documentElement) {
      break;
    }
    const style = window.getComputedStyle(node);
    if (style.overflowX !== 'visible' || style.overflowY !== 'visible') {
      const around = node.getBoundingClientRect();
      if (around.width > 0 && around.height > 0) {
        const edges: string[] = [];
        if (rect.left < around.left - POPUP_TOLERANCE_PX) edges.push('left');
        if (rect.right > around.right + POPUP_TOLERANCE_PX) edges.push('right');
        if (rect.top < around.top - POPUP_TOLERANCE_PX) edges.push('top');
        if (rect.bottom > around.bottom + POPUP_TOLERANCE_PX) edges.push('bottom');
        if (edges.length > 0) {
          out.push(`${objectNameOf(node) || node.localName}:${edges.join('/')}`);
        }
      }
    }
    if (node === stop) {
      break;
    }
  }
  return out;
}

function roundedRect(rect: DOMRect): PopupHealth['rect'] {
  return {
    left: Math.round(rect.left),
    top: Math.round(rect.top),
    right: Math.round(rect.right),
    bottom: Math.round(rect.bottom),
    width: Math.round(rect.width),
    height: Math.round(rect.height),
  };
}

/** Every open menu, popover and tooltip: where it is, what cuts it off, what is under it. */
export function inspectOpenPopupsHealth(): PopupHealth[] {
  if (!hasLayout()) return [];
  const size = windowSize();
  const out: PopupHealth[] = [];
  for (const el of document.querySelectorAll(POPUP_HEALTH_SELECTOR)) {
    if (!isShown(el)) continue;
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) continue;
    const clippedEdges: string[] = [];
    if (rect.left < -POPUP_TOLERANCE_PX) clippedEdges.push('left');
    if (rect.right > size.width + POPUP_TOLERANCE_PX) clippedEdges.push('right');
    if (rect.top < -POPUP_TOLERANCE_PX) clippedEdges.push('top');
    if (rect.bottom > size.height + POPUP_TOLERANCE_PX) clippedEdges.push('bottom');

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
      rect: roundedRect(rect),
      clippedEdges,
      obscuredItems,
      coveredBy: chromeOver(rect),
      clippedByAncestors: clippingAncestors(el, rect),
    });
  }
  return out;
}

export interface RawPopup {
  objectName: string;
  placement: string | null;
  rect: { left: number; top: number; right: number; bottom: number; width: number; height: number };
  viewport: { width: number; height: number };
  items: Array<{
    objectName: string;
    text: string;
    visible: boolean;
    enabled: boolean;
    onScreen: boolean;
    obscured: boolean;
  }>;
  coveredBy: string[];
  clippedByAncestors: string[];
}

/** The DOM half of the Node-side popup judge (`evaluatePopupHealth`): one open popup, measured. */
export function inspectPopup(selector: string): RawPopup | null {
  const el = document.querySelector(selector);
  if (!el) return null;
  const rect = el.getBoundingClientRect();
  const size = windowSize();
  const items: RawPopup['items'] = [];
  for (const item of el.querySelectorAll(POPUP_ACTION_SELECTOR)) {
    const box = item.getBoundingClientRect();
    if (box.width <= 0 || box.height <= 0) continue;
    const centre = centerOf(item);
    const inPopup =
      centre.x >= rect.left && centre.x <= rect.right && centre.y >= rect.top && centre.y <= rect.bottom;
    const visibleOnScreen =
      inPopup && centre.x >= 0 && centre.x < size.width && centre.y >= 0 && centre.y < size.height;
    let obscured = false;
    if (visibleOnScreen && typeof document.elementFromPoint === 'function') {
      const hit = document.elementFromPoint(centre.x, centre.y);
      obscured = !(hit && (hit === item || item.contains(hit) || hit.contains(item)));
    }
    items.push({
      objectName: objectNameOf(item),
      text: textOf(item).slice(0, 80),
      visible: true,
      enabled: true,
      onScreen: visibleOnScreen,
      obscured,
    });
  }
  return {
    objectName: objectNameOf(el) || selector,
    placement: el.getAttribute('data-placement') || null,
    rect: {
      left: rect.left,
      top: rect.top,
      right: rect.right,
      bottom: rect.bottom,
      width: rect.width,
      height: rect.height,
    },
    viewport: size,
    items,
    coveredBy: chromeOver(rect),
    clippedByAncestors: clippingAncestors(el, rect),
  };
}

/**
 * The focus losses the tracker has seen after `after` (a `seq` read before), as findings. The
 * sweeps read it right after they close an overlay, to name the surface that lost the focus.
 */
export function collectFocusFindings(
  after = 0,
  where: { theme: string; language: string } = {
    theme: document.documentElement.dataset.theme ?? '',
    language: document.documentElement.lang || '',
  },
): LayoutFinding[] {
  return focusFindingsSince(after).map((event) => ({
    kind: 'focus-lost',
    rule: FINDING_RULES['focus-lost'],
    objectName: event.opener,
    role: 'overlay',
    text: clip(event.overlay),
    theme: where.theme,
    language: where.language,
    detail: { overlay: event.overlay, opener: event.opener, openerConnected: event.openerConnected },
    seq: event.seq,
  }));
}

// ---- The probe -----------------------------------------------------------------------------------

function overflowOffenders(clientWidth: number): LayoutHealth['overflowing'] {
  const out: LayoutHealth['overflowing'] = [];
  const limit = clientWidth + 1;
  for (const el of document.querySelectorAll('body *')) {
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0 || rect.right <= limit) continue;
    out.push({
      tag: el.localName,
      testid: el.getAttribute('data-testid'),
      cls: typeof el.className === 'string' ? el.className.trim().split(/\s+/).slice(0, 2).join('.') : '',
      right: Math.round(rect.right),
      width: Math.round(rect.width),
    });
    if (out.length >= 5) break;
  }
  return out;
}

/** One reading of the screen: the old geometry plus the five DESIGN.md measurements. */
export function collectLayoutHealth(options: LayoutProbeOptions = {}): LayoutHealth {
  const startedAt = now();
  const docEl = document.documentElement;
  const scrollWidth = docEl.scrollWidth;
  const clientWidth = docEl.clientWidth;
  const overflow = clientWidth > 0 && scrollWidth > clientWidth + 1;
  const renderErrorEl = document.querySelector<HTMLElement>('[data-testid="render-error"]');
  const renderError = renderErrorEl
    ? collapse(renderErrorEl.innerText || renderErrorEl.textContent || 'render-error').slice(0, 300)
    : null;
  const bodyText = (document.body?.innerText || document.body?.textContent || '').trim();
  const popups = inspectOpenPopupsHealth();
  const clippedPopups = popups.filter(
    (p) =>
      p.clippedEdges.length > 0 ||
      p.obscuredItems.length > 0 ||
      p.coveredBy.length > 0 ||
      p.clippedByAncestors.length > 0,
  );

  const ctx: Context = {
    theme: docEl.dataset.theme ?? '',
    language: docEl.lang || '',
    perKind: options.maxFindingsPerKind ?? 200,
    findings: [],
    counts: { contrast: 0, 'target-size': 0, 'focus-lost': 0, 'hover-only': 0, placeholder: 0 },
  };
  const contrast = checkContrast(ctx, startedAt, options.maxTextElements ?? 2000, options.budgetMs ?? 250);
  const { px, source } = touchTargetPx();
  const targets = isPhoneShell()
    ? checkTargets(ctx, options.budgetMs ?? 1000)
    : { skipped: 'not the phone layout' };
  const hoverOnly = checkHoverOnly(ctx);
  const placeholders = checkPlaceholders(ctx);
  const focusReturn = focusTrackingStats();
  ctx.findings.push(...collectFocusFindings(0, ctx));
  return {
    scrollWidth,
    clientWidth,
    overflow,
    overflowing: overflow ? overflowOffenders(clientWidth) : [],
    renderError,
    bodyLength: bodyText.length,
    popups,
    clippedPopups,
    findings: ctx.findings,
    thresholds: {
      textContrast: DESIGN_TEXT_CONTRAST,
      largeTextContrast: DESIGN_LARGE_TEXT_CONTRAST,
      touchTargetPx: px,
      touchTargetSource: source,
    },
    checks: { contrast, targets, hoverOnly, placeholders, focusReturn },
    probeMs: round(now() - startedAt, 1),
  };
}
