/**
 * Does the focus come back when an overlay closes? DESIGN.md asks that every control keeps its
 * focus ring and a keyboard user is never dropped on the page's top: a menu, dialog or popover
 * that closes with the focus on `<body>` loses them (docs/TAURI.md "Layout-health probe").
 *
 * The tracker watches the page and does not hook the overlay code: many overlays are written by
 * hand and never go through `overlayStack.ts`. It runs only on demand (the remote control's first
 * request, or the Android sweep through `layoutProbe()`): a normal start pays nothing.
 *
 * What it sees:
 *  - `focusin` outside every shown overlay is remembered as the opener of the next overlay;
 *  - a `MutationObserver` notices overlays appearing and going away, and the end of an animation those
 *    that were still transparent when they appeared (a menu fades in, and a busy page looks late);
 *  - once the last overlay is gone it waits for the page to settle (React restores the focus in an
 *    effect after the commit; a window nobody sees draws no frames, so it waits by timer, not by
 *    `requestAnimationFrame`) and judges where the focus is.
 *
 * Judged: `<body>`, `<html>` or nothing holds the focus after the close, and the opener is known
 * → a `focus-lost` event. Not judged, and only counted (`unjudged`): the opener is unknown (the
 * overlay was opened by a tap that focused nothing), or the overlay was dismissed by a press
 * outside it (the focus goes where the user pressed).
 */

import { isShown, locatorOf, objectNameOf, OVERLAY_SELECTOR, roleOf } from './domItems';

/** One focus that did not come back. */
export interface FocusLostEvent {
  kind: 'focus-lost';
  seq: number;
  /** The overlay that closed: its `data-testid`/`id`, else its role. */
  overlay: string;
  /** The control that had the focus before the overlay opened: its test id, else where it is. */
  opener: string;
  /** Whether that control is still on the page (an action may have removed it). */
  openerConnected: boolean;
}

export interface FocusTrackingStats {
  tracking: boolean;
  /** Overlays that closed since tracking started. */
  closes: number;
  /** Closes the tracker could not judge (no known opener, or dismissed by an outside press). */
  unjudged: number;
}

/** How long after the last overlay closed the focus is judged (milliseconds). */
export const focusTrackerTimings = {
  /** React's effects restore the focus after the commit; a press and its dismissal are this close. */
  settle: 120,
  /** Mutations are coalesced for this long. */
  coalesce: 16,
  /** A press outside an overlay this recently before it closed dismissed it. */
  pressWindow: 600,
};

const MAX_EVENTS = 50;

interface Session {
  opener: WeakRef<Element> | null;
  openerLabel: string;
  overlay: string;
  /** When the overlay appeared: a press before it (the one that opened it) dismissed nothing. */
  startedAt: number;
}

interface Tracker {
  observer: MutationObserver;
  onFocusIn: (event: FocusEvent) => void;
  onPress: (event: Event) => void;
  scanTimer: number | null;
  judgeTimer: number | null;
}

let tracker: Tracker | null = null;
let lastOutside: WeakRef<Element> | null = null;
let lastPress: { at: number; inside: boolean } | null = null;
let session: Session | null = null;
let seq = 0;
let closes = 0;
let unjudged = 0;
const events: FocusLostEvent[] = [];

function shownOverlays(): Element[] {
  return Array.from(document.querySelectorAll(OVERLAY_SELECTOR)).filter(isShown);
}

function nameOf(el: Element): string {
  return objectNameOf(el) || roleOf(el) || el.localName;
}

function isBlankFocus(active: Element | null): boolean {
  return active === null || active === document.body || active === document.documentElement;
}

function judge(): void {
  if (!tracker) {
    return;
  }
  tracker.judgeTimer = null;
  if (typeof document === 'undefined') {
    stopFocusTracking();
    return;
  }
  const ended = session;
  if (!ended || shownOverlays().length > 0) {
    return;
  }
  session = null;
  closes += 1;
  const pressed = lastPress;
  const dismissedOutside =
    pressed !== null &&
    !pressed.inside &&
    pressed.at >= ended.startedAt &&
    performance.now() - pressed.at <=
      focusTrackerTimings.settle + focusTrackerTimings.pressWindow;
  if (dismissedOutside) {
    unjudged += 1;
    return;
  }
  if (!isBlankFocus(document.activeElement)) {
    return;
  }
  const opener = ended.opener?.deref() ?? null;
  if (opener === null) {
    unjudged += 1;
    return;
  }
  seq += 1;
  events.push({
    kind: 'focus-lost',
    seq,
    overlay: ended.overlay,
    opener: ended.openerLabel,
    openerConnected: opener.isConnected,
  });
  if (events.length > MAX_EVENTS) {
    events.shift();
  }
}

function scan(): void {
  if (!tracker) {
    return;
  }
  tracker.scanTimer = null;
  if (typeof document === 'undefined' || typeof window === 'undefined') {
    stopFocusTracking();
    return;
  }
  const open = shownOverlays();
  if (open.length > 0) {
    if (tracker.judgeTimer !== null) {
      window.clearTimeout(tracker.judgeTimer);
      tracker.judgeTimer = null;
    }
    if (!session) {
      const opener = lastOutside?.deref() ?? null;
      session = {
        opener: opener && opener.isConnected ? new WeakRef(opener) : null,
        openerLabel: opener ? locatorOf(opener) : '',
        overlay: nameOf(open[0]!),
        startedAt: performance.now(),
      };
    }
    return;
  }
  if (session && tracker.judgeTimer === null) {
    tracker.judgeTimer = window.setTimeout(judge, focusTrackerTimings.settle);
  }
}

function scheduleScan(): void {
  if (
    tracker &&
    tracker.scanTimer === null &&
    typeof window !== 'undefined' &&
    typeof document !== 'undefined'
  ) {
    tracker.scanTimer = window.setTimeout(scan, focusTrackerTimings.coalesce);
  }
}

/** Starts watching (idempotent). */
export function startFocusTracking(): void {
  if (tracker || typeof document === 'undefined' || typeof MutationObserver === 'undefined') {
    return;
  }
  const onFocusIn = (event: FocusEvent): void => {
    const target = event.target;
    if (!(target instanceof Element) || target === document.body) {
      return;
    }
    // Inside an overlay by where it is, not by whether it is shown yet: the focus moves into a
    // menu while it still fades in, and the item is no opener of anything.
    if (target.closest(OVERLAY_SELECTOR) === null) {
      lastOutside = new WeakRef(target);
    }
  };
  const onPress = (event: Event): void => {
    const target = event.target;
    const inside = target instanceof Element && target.closest(OVERLAY_SELECTOR) !== null;
    lastPress = { at: performance.now(), inside };
  };
  const observer = new MutationObserver(scheduleScan);
  observer.observe(document.body, {
    childList: true,
    subtree: true,
    attributes: true,
    attributeFilter: ['open', 'hidden', 'aria-hidden', 'class', 'style', 'data-state'],
  });
  document.addEventListener('animationend', scheduleScan, true);
  document.addEventListener('focusin', onFocusIn, true);
  document.addEventListener('pointerdown', onPress, true);
  document.addEventListener('mousedown', onPress, true);
  document.addEventListener('touchstart', onPress, true);
  tracker = { observer, onFocusIn, onPress, scanTimer: null, judgeTimer: null };
  const active = document.activeElement;
  if (active && !isBlankFocus(active) && active.closest(OVERLAY_SELECTOR) === null) {
    lastOutside = new WeakRef(active);
  }
  // An overlay that is already open belongs to this watch too.
  scan();
}

/** Stops watching and forgets everything (tests; the page never calls it). */
export function stopFocusTracking(): void {
  if (!tracker) {
    return;
  }
  tracker.observer.disconnect();
  if (typeof document !== 'undefined') {
    document.removeEventListener('animationend', scheduleScan, true);
    document.removeEventListener('focusin', tracker.onFocusIn, true);
    document.removeEventListener('pointerdown', tracker.onPress, true);
    document.removeEventListener('mousedown', tracker.onPress, true);
    document.removeEventListener('touchstart', tracker.onPress, true);
  }
  if (tracker.scanTimer !== null) {
    globalThis.clearTimeout(tracker.scanTimer);
  }
  if (tracker.judgeTimer !== null) {
    globalThis.clearTimeout(tracker.judgeTimer);
  }
  tracker = null;
  lastOutside = null;
  lastPress = null;
  session = null;
  seq = 0;
  closes = 0;
  unjudged = 0;
  events.length = 0;
}

/** The focus losses after `after` (a `seq` seen before; 0 for all that are kept). */
export function focusFindingsSince(after = 0): FocusLostEvent[] {
  return events.filter((event) => event.seq > after);
}

/** The newest `seq` so far: pass it to `focusFindingsSince` later. */
export function lastFocusSeq(): number {
  return seq;
}

export function focusTrackingStats(): FocusTrackingStats {
  return { tracking: tracker !== null, closes, unjudged };
}
