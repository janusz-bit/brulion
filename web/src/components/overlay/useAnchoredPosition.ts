import { useEffect, useLayoutEffect, useState, type CSSProperties, type RefObject } from 'react';

/** Gap kept between a popover and the window's (or the fixed chrome's) edge. */
export const POPOVER_MARGIN = 8;
/** Gap between a popover and the control it is anchored under. */
export const ANCHOR_GAP = 4;

/**
 * Bars fixed to the window's edge that a popover must never cover: the desktop's status bar and the
 * phone's floating pill. Their rectangles are taken off the room a popover may use.
 */
export const FIXED_CHROME_SELECTORS = [
  '[data-testid="status-bar"]',
  '[data-testid="mobile-pill"]',
] as const;

/**
 * Where a popover is anchored: under a control (its live rectangle), beside a rectangle measured
 * by the caller (a row the popover must not cover), or at a point (a right-click).
 */
export type PopoverAnchor =
  | { element: HTMLElement | null }
  | { ref: RefObject<HTMLElement | null> }
  | { rect: AnchorRect }
  | { x: number; y: number };

/** Which side of the anchor a popover opens on and which edge it lines up with. */
export type PopoverPlacement =
  | 'bottom-start'
  | 'bottom-end'
  | 'bottom'
  | 'top-start'
  | 'top'
  | 'right-start'
  | 'right';

export interface AnchorRect {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

export interface SafeArea {
  top: number;
  bottom: number;
  left: number;
  right: number;
}

/**
 * The part of a `width` × `height` window a popover may use: the window less `POPOVER_MARGIN`
 * at every edge and less any fixed chrome (status bar, phone pill) docked at its top or bottom.
 */
export function safeArea(
  width: number,
  height: number,
  root: ParentNode | null = typeof document !== 'undefined' ? document : null,
): SafeArea {
  let top = POPOVER_MARGIN;
  let bottom = height - POPOVER_MARGIN;
  if (root) {
    for (const selector of FIXED_CHROME_SELECTORS) {
      for (const el of Array.from(root.querySelectorAll<HTMLElement>(selector))) {
        const rect = el.getBoundingClientRect();
        if (rect.height <= 0 || rect.width <= 0) continue;
        if (rect.bottom <= 0 || rect.top >= height) continue;
        if (rect.top + rect.height / 2 >= height / 2) {
          bottom = Math.min(bottom, rect.top - POPOVER_MARGIN);
        } else {
          top = Math.max(top, rect.bottom + POPOVER_MARGIN);
        }
      }
    }
  }
  return { top, bottom: Math.max(top, bottom), left: POPOVER_MARGIN, right: width - POPOVER_MARGIN };
}

/** The rectangle a popover keeps clear of: an element's box, or a zero-size box at a point. */
export function anchorRectOf(anchor: PopoverAnchor | null): AnchorRect | null {
  if (!anchor) return null;
  if ('element' in anchor || 'ref' in anchor) {
    const el = 'ref' in anchor ? anchor.ref.current : anchor.element;
    if (!el || !el.isConnected) return null;
    const rect = el.getBoundingClientRect();
    return { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom };
  }
  if ('rect' in anchor) return anchor.rect;
  return { left: anchor.x, top: anchor.y, right: anchor.x, bottom: anchor.y };
}

/**
 * Pure placement: a popover of `size` anchored at `rect` inside `area`. It opens on the side the
 * placement names when it fits, on the opposite side when that fits, else on the side with more
 * room with its height capped to that room (and scrolling) — never over the anchor. Horizontally
 * it is clamped into the area. A popover taller than the whole area is capped to it.
 */
export function computeAnchoredPosition(
  rect: AnchorRect,
  size: { width: number; height: number },
  area: SafeArea,
  placement: PopoverPlacement = 'bottom-start',
  gap = rect.left === rect.right && rect.top === rect.bottom ? 0 : ANCHOR_GAP,
): CSSProperties {
  const { width, height } = size;
  // An anchor outside the area (a right-click reported past the window's edge, a control scrolled
  // half out) is first pulled into it.
  const clampX = (v: number) => Math.max(area.left, Math.min(v, area.right));
  const clampY = (v: number) => Math.max(area.top, Math.min(v, area.bottom));
  rect = {
    left: clampX(rect.left),
    right: clampX(rect.right),
    top: clampY(rect.top),
    bottom: clampY(rect.bottom),
  };
  const clampLeft = (left: number) =>
    Math.max(area.left, Math.min(left, area.right - width));

  if (placement === 'right-start' || placement === 'right') {
    const room = area.bottom - area.top;
    let left = rect.right + gap;
    if (left + width > area.right && rect.left - gap - width >= area.left) {
      left = rect.left - gap - width;
    }
    left = clampLeft(left);
    if (height >= room) return { left, top: area.top, maxHeight: room, overflowY: 'auto' };
    const wantTop =
      placement === 'right' ? (rect.top + rect.bottom) / 2 - height / 2 : rect.top;
    const top = Math.max(area.top, Math.min(wantTop, area.bottom - height));
    return { left, top };
  }

  let left: number;
  if (placement === 'bottom-end') left = rect.right - width;
  else if (placement === 'bottom' || placement === 'top')
    left = (rect.left + rect.right) / 2 - width / 2;
  else left = rect.left;
  left = clampLeft(left);

  const roomBelow = area.bottom - (rect.bottom + gap);
  const roomAbove = rect.top - gap - area.top;
  const preferAbove = placement === 'top-start' || placement === 'top';
  const fitsBelow = height <= roomBelow;
  const fitsAbove = height <= roomAbove;

  const below = (): CSSProperties => ({ left, top: rect.bottom + gap });
  const above = (): CSSProperties => ({ left, top: rect.top - gap - height });

  if (preferAbove ? fitsAbove : fitsBelow) return preferAbove ? above() : below();
  if (preferAbove ? fitsBelow : fitsAbove) return preferAbove ? below() : above();

  const whole = area.bottom - area.top;
  if (roomBelow <= 0 && roomAbove <= 0) {
    // The anchor fills the window (or sits off it): use all of it.
    return { left, top: area.top, maxHeight: Math.max(0, whole), overflowY: 'auto' };
  }
  if (roomBelow >= roomAbove) {
    return { left, top: rect.bottom + gap, maxHeight: Math.max(0, roomBelow), overflowY: 'auto' };
  }
  const capped = Math.max(0, roomAbove);
  return { left, top: rect.top - gap - capped, maxHeight: capped, overflowY: 'auto' };
}

/**
 * Where a popover opened at `anchor` goes so that all of it stays in the window and off the fixed
 * chrome: its real size is measured once it is drawn (`fallback` until then, and where nothing is
 * laid out); see `computeAnchoredPosition` for the sides. Re-measured on window resize.
 */
export function useAnchoredPosition(
  ref: RefObject<HTMLElement | null>,
  anchor: PopoverAnchor | null,
  enabled: boolean,
  fallback: { width: number; height: number },
  placement: PopoverPlacement = 'bottom-start',
): CSSProperties | undefined {
  const [size, setSize] = useState<{ width: number; height: number } | null>(null);
  const [viewportSize, setViewportSize] = useState(() => ({
    width: typeof window !== 'undefined' ? window.innerWidth : 1200,
    height: typeof window !== 'undefined' ? window.innerHeight : 800,
  }));
  const [, setRepositionTick] = useState(0);
  const isElementAnchor = anchor !== null && ('element' in anchor || 'ref' in anchor);
  const rect = enabled ? anchorRectOf(anchor) : null;

  useLayoutEffect(() => {
    if (!enabled) return;
    if (!rect && anchor && 'ref' in anchor && anchor.ref.current?.isConnected) {
      setRepositionTick((n) => n + 1);
    }
    const el = ref.current;
    if (!el) return;
    const measured = el.getBoundingClientRect();
    const width = measured.width || el.offsetWidth;
    // `scrollHeight`: the full height even while capped by a `maxHeight` set from an earlier size.
    const height = Math.max(measured.height || el.offsetHeight, el.scrollHeight || 0);
    if (width <= 0 || height <= 0) return;
    setSize((prev) =>
      prev && Math.abs(prev.width - width) < 1 && Math.abs(prev.height - height) < 1
        ? prev
        : { width, height },
    );
  });

  useEffect(() => {
    if (!enabled) return;
    const onResize = () =>
      setViewportSize({ width: window.innerWidth, height: window.innerHeight });
    const onScroll = (event: Event) => {
      if (ref.current && event.target instanceof Node && ref.current.contains(event.target)) return;
      setRepositionTick((n) => n + 1);
    };
    window.addEventListener('resize', onResize);
    if (isElementAnchor) window.addEventListener('scroll', onScroll, true);
    return () => {
      window.removeEventListener('resize', onResize);
      if (isElementAnchor) window.removeEventListener('scroll', onScroll, true);
    };
  }, [enabled, isElementAnchor, ref]);

  if (!enabled || !rect) return undefined;
  return computeAnchoredPosition(
    rect,
    { width: size?.width ?? fallback.width, height: size?.height ?? fallback.height },
    safeArea(viewportSize.width, viewportSize.height),
    placement,
  );
}

/**
 * The point-anchored form used by the task status and date menus: a popover at `anchor` (a
 * right-click or the spot under a row), kept in the window and off the fixed chrome.
 */
export function useViewportClampedPopover(
  ref: RefObject<HTMLElement | null>,
  anchor: { x: number; y: number } | null,
  enabled: boolean,
  fallback: { width: number; height: number },
): CSSProperties | undefined {
  return useAnchoredPosition(ref, anchor, enabled, fallback, 'bottom-start');
}
