import { useEffect, useRef, useState, type RefObject } from 'react';
import { BACK_PRIORITY, useAndroidBackHandler } from '@/shell/androidBack';
import { useOverlay } from '@/shell/overlayStack';

let nextOrder = 1;

/** The attribute a surface carries so overlays opened after it (nested ones) count as inside it. */
export const OVERLAY_ORDER_ATTR = 'data-overlay-order';

function laterOverlayHolds(target: Node, order: number): boolean {
  const el = target instanceof Element ? target : target.parentElement;
  let cursor = el?.closest<HTMLElement>(`[${OVERLAY_ORDER_ATTR}]`) ?? null;
  while (cursor) {
    const value = Number(cursor.getAttribute(OVERLAY_ORDER_ATTR));
    if (Number.isFinite(value) && value > order) return true;
    cursor = cursor.parentElement?.closest<HTMLElement>(`[${OVERLAY_ORDER_ATTR}]`) ?? null;
  }
  return false;
}

export interface DismissableOptions {
  /** The control that opened the surface: a press on it is left to its own toggle. */
  triggerRef?: RefObject<HTMLElement | null>;
  /** Also close when the window is resized or loses focus (a context menu at a fixed point). */
  closeOnWindowChange?: boolean;
  /** Close when something outside the surface scrolls (default true). */
  closeOnScroll?: boolean;
}

/**
 * The one dismissal contract of a non-modal overlay (popover, menu, sheet):
 * - Escape through the overlay stack (`useOverlay`, non-blocking so global shortcuts stay alive),
 *   so it closes this overlay only and never a dialog under it;
 * - Android's Back (`BACK_PRIORITY.POPOVER`, above a `Modal`'s tier);
 * - a press outside the surface and its trigger (capture phase, so it closes before the press
 *   opens another menu);
 * - the focus leaving the surface for something outside it (a keyboard shortcut that opened the
 *   palette, a Tab out);
 * - optionally a scroll outside the surface, a window resize or the window losing focus.
 * An overlay opened after this one (a submenu, a nested popover) counts as inside it.
 *
 * Returns the value for the surface's `data-overlay-order` attribute.
 */
export function useDismissable(
  open: boolean,
  surfaceRef: RefObject<HTMLElement | null>,
  onClose: () => void,
  options: DismissableOptions = {},
): number {
  const [orderState, setOrderState] = useState(() => ({ open, order: nextOrder++ }));
  if (open !== orderState.open) {
    setOrderState({ open, order: open ? nextOrder++ : orderState.order });
  }
  const order = orderState.order;
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;
  const { triggerRef, closeOnWindowChange = false, closeOnScroll = true } = options;

  useOverlay(open, {
    blocking: false,
    onEscape: () => {
      onCloseRef.current();
      return true;
    },
  });
  useAndroidBackHandler(open, BACK_PRIORITY.POPOVER, () => {
    onCloseRef.current();
    return true;
  });

  useEffect(() => {
    if (!open) return;
    const inside = (target: EventTarget | null): boolean => {
      if (!(target instanceof Node)) return false;
      if (surfaceRef.current?.contains(target)) return true;
      if (triggerRef?.current?.contains(target)) return true;
      return laterOverlayHolds(target, order);
    };
    const onPointerDown = (event: Event) => {
      if (!inside(event.target)) onCloseRef.current();
    };
    const onFocusIn = (event: FocusEvent) => {
      const target = event.target;
      if (target === document.body || target === window) return;
      if (!inside(target)) onCloseRef.current();
    };
    const onScroll = (event: Event) => {
      if (inside(event.target)) return;
      onCloseRef.current();
    };
    const onWindowChange = () => onCloseRef.current();

    window.addEventListener('pointerdown', onPointerDown, true);
    // `mousedown` too: WebKitGTK and test environments that send only mouse events.
    window.addEventListener('mousedown', onPointerDown, true);
    document.addEventListener('focusin', onFocusIn, true);
    if (closeOnScroll) window.addEventListener('scroll', onScroll, true);
    if (closeOnWindowChange) {
      window.addEventListener('resize', onWindowChange);
      window.addEventListener('blur', onWindowChange);
    }
    return () => {
      window.removeEventListener('pointerdown', onPointerDown, true);
      window.removeEventListener('mousedown', onPointerDown, true);
      document.removeEventListener('focusin', onFocusIn, true);
      if (closeOnScroll) window.removeEventListener('scroll', onScroll, true);
      if (closeOnWindowChange) {
        window.removeEventListener('resize', onWindowChange);
        window.removeEventListener('blur', onWindowChange);
      }
    };
  }, [open, surfaceRef, triggerRef, closeOnScroll, closeOnWindowChange, order]);

  return order;
}
