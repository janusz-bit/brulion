import { useCallback, useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from 'react';

/** Minimum pointer travel (px) before mouse/pen initiates a drag. */
export const POINTER_DRAG_THRESHOLD_PX = 6;
/** Stationary touch hold duration (ms) before a touch drag activates. */
export const TOUCH_LONG_PRESS_MS = 350;
/** Touch movement slop (px) before activation that cancels drag so native scrolling stays smooth. */
export const TOUCH_SCROLL_CANCEL_PX = 8;

const CLICK_SUPPRESS_WINDOW_MS = 300;

export interface PointerDragPreview {
  /** Primary display text rendered in the floating drag ghost. */
  label: string;
  /** Optional secondary badge/meta text (e.g. time or column). */
  meta?: string;
}

export interface ActivePointerDrag<TItem> extends PointerDragPreview {
  item: TItem;
  pointerType: string;
  x: number;
  y: number;
  offsetX: number;
  offsetY: number;
  width: number;
}

export interface UsePointerDragOptions<TItem, TDropTarget> {
  /** Disable starting new drags (e.g. read-only views). */
  disabled?: boolean;
  /** Movement threshold in pixels for mouse/pen drag activation. Defaults to 6px. */
  dragThresholdPx?: number;
  /** Long-press delay in ms for touch drag activation. Defaults to 350ms. */
  touchDelayMs?: number;
  /** Movement distance in pixels that cancels a pending touch long-press. Defaults to 8px. */
  touchScrollCancelPx?: number;
  /** Resolve the drop target under viewport coordinates `(clientX, clientY)`. */
  resolveDropTarget: (clientX: number, clientY: number, item: TItem) => TDropTarget | null;
  /** Called once a drag ends over a non-null drop target. */
  onDrop: (item: TItem, target: TDropTarget) => void;
  /** Optional hook called when drag actually activates (after threshold / long-press). */
  onDragStart?: (item: TItem) => void;
  /** Optional hook called when an active drag cancels (Escape, pointercancel, blur, or no target). */
  onCancel?: (item: TItem) => void;
  /** Return true to skip initiating drag for a given pointerdown event. */
  shouldIgnoreStart?: (event: ReactPointerEvent<HTMLElement>) => boolean;
  /** Optional horizontally/vertically scrollable container to nudge when dragging near its edges. */
  autoScrollContainer?: () => HTMLElement | null;
}

export interface UsePointerDragReturn<TItem, TDropTarget> {
  activeDrag: ActivePointerDrag<TItem> | null;
  overTarget: TDropTarget | null;
  isDragging: boolean;
  startPointerDrag: (
    event: ReactPointerEvent<HTMLElement>,
    item: TItem,
    preview: PointerDragPreview,
  ) => void;
  cancelDrag: () => void;
}

interface PendingSession<TItem> {
  phase: 'pending' | 'dragging';
  item: TItem;
  label: string;
  meta?: string;
  pointerId: number;
  pointerType: string;
  startX: number;
  startY: number;
  lastX: number;
  lastY: number;
  offsetX: number;
  offsetY: number;
  width: number;
  sourceEl: HTMLElement;
  captured: boolean;
  overTarget: unknown;
}

function isInteractiveFormTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (
    target instanceof HTMLInputElement ||
    target instanceof HTMLTextAreaElement ||
    target instanceof HTMLSelectElement ||
    target.isContentEditable
  ) {
    return true;
  }
  return Boolean(target.closest('[data-dnd-no-drag="true"]'));
}

/**
 * Hit-tests a drop target matching `selector` at viewport coordinates `(clientX, clientY)`.
 * Uses native `document.elementsFromPoint` / `elementFromPoint` in browsers & Android WebView
 * (ignoring the floating ghost), with a bounding-rect fallback for headless DOM environments.
 */
export function findDropTargetAtPoint<TTarget extends string = string>(
  clientX: number,
  clientY: number,
  selector: string,
  extractTarget: (el: HTMLElement) => TTarget | null,
  scope?: ParentNode | null,
): TTarget | null {
  const root: ParentNode = scope ?? document;

  if (typeof document.elementsFromPoint === 'function') {
    const stack = document.elementsFromPoint(clientX, clientY);
    for (const node of stack) {
      if (!(node instanceof Element)) continue;
      if (node.closest('[data-dnd-ghost="true"]')) continue;
      const match = node.closest<HTMLElement>(selector);
      if (match && (root === document || root.contains(match))) {
        const value = extractTarget(match);
        if (value !== null) return value;
      }
    }
    return null;
  }

  if (typeof document.elementFromPoint === 'function') {
    const el = document.elementFromPoint(clientX, clientY);
    if (el && !el.closest('[data-dnd-ghost="true"]')) {
      const match = el.closest<HTMLElement>(selector);
      if (match && (root === document || root.contains(match))) {
        const value = extractTarget(match);
        if (value !== null) return value;
      }
    }
    return null;
  }

  // Fallback for DOM test environments without `elementFromPoint` (e.g. jsdom).
  const candidates = Array.from(root.querySelectorAll<HTMLElement>(selector));
  let best: { area: number; value: TTarget } | null = null;
  for (const el of candidates) {
    const r = el.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0) continue;
    if (clientX >= r.left && clientX <= r.right && clientY >= r.top && clientY <= r.bottom) {
      const value = extractTarget(el);
      if (value === null) continue;
      const area = r.width * r.height;
      if (!best || area <= best.area) {
        best = { area, value };
      }
    }
  }
  return best?.value ?? null;
}

/**
 * Reusable Pointer-Events drag-and-drop hook supporting:
 * - Mouse / pen: immediate drag once pointer moves >= `dragThresholdPx` (default 6px).
 * - Touch (`pointerType === 'touch'`): stationary long-press activation (`touchDelayMs`, default 350ms),
 *   cancelling silently if the finger moves > `touchScrollCancelPx` (default 8px) or a container scrolls
 *   before activation so WebView vertical/horizontal scrolling remains completely smooth.
 * - Clean pointer capture, `Escape` / `pointercancel` / `blur` cancellation, click suppression after
 *   an active drag, and guaranteed zero leaked window listeners or timers on unmount.
 */
export function usePointerDrag<TItem, TDropTarget>(
  options: UsePointerDragOptions<TItem, TDropTarget>,
): UsePointerDragReturn<TItem, TDropTarget> {
  const {
    disabled = false,
    dragThresholdPx = POINTER_DRAG_THRESHOLD_PX,
    touchDelayMs = TOUCH_LONG_PRESS_MS,
    touchScrollCancelPx = TOUCH_SCROLL_CANCEL_PX,
  } = options;

  const [activeDrag, setActiveDrag] = useState<ActivePointerDrag<TItem> | null>(null);
  const [overTarget, setOverTarget] = useState<TDropTarget | null>(null);

  const optionsRef = useRef(options);
  optionsRef.current = options;

  const mountedRef = useRef(true);
  const sessionRef = useRef<PendingSession<TItem> | null>(null);
  const longPressTimerRef = useRef<number | null>(null);
  const detachListenersRef = useRef<(() => void) | null>(null);
  const clickSuppressCleanupRef = useRef<(() => void) | null>(null);

  const clearLongPressTimer = useCallback(() => {
    if (longPressTimerRef.current !== null) {
      window.clearTimeout(longPressTimerRef.current);
      longPressTimerRef.current = null;
    }
  }, []);

  const clearClickSuppressor = useCallback(() => {
    if (clickSuppressCleanupRef.current) {
      clickSuppressCleanupRef.current();
      clickSuppressCleanupRef.current = null;
    }
  }, []);

  const installClickSuppressor = useCallback(
    (sourceEl: HTMLElement) => {
      clearClickSuppressor();
      const onClick = (ev: MouseEvent) => {
        const target = ev.target;
        const isSameSubtree =
          target instanceof Node && (sourceEl.contains(target) || target.contains(sourceEl));
        if (isSameSubtree) {
          ev.preventDefault();
          ev.stopPropagation();
        }
        clearClickSuppressor();
      };
      const onNextPointerDown = () => {
        // A new pointer gesture has begun — never suppress its resulting click.
        clearClickSuppressor();
      };
      window.addEventListener('click', onClick, true);
      window.addEventListener('pointerdown', onNextPointerDown, true);
      const timer = window.setTimeout(() => {
        clearClickSuppressor();
      }, CLICK_SUPPRESS_WINDOW_MS);
      clickSuppressCleanupRef.current = () => {
        window.clearTimeout(timer);
        window.removeEventListener('click', onClick, true);
        window.removeEventListener('pointerdown', onNextPointerDown, true);
      };
    },
    [clearClickSuppressor],
  );

  const endSession = useCallback(
    (notifyCancel: boolean) => {
      const current = sessionRef.current;
      sessionRef.current = null;
      clearLongPressTimer();

      if (detachListenersRef.current) {
        detachListenersRef.current();
        detachListenersRef.current = null;
      }

      if (current?.captured) {
        try {
          current.sourceEl.releasePointerCapture?.(current.pointerId);
        } catch {
          // Element may already be detached or capture already released.
        }
      }

      if (typeof document !== 'undefined') {
        delete document.documentElement.dataset.dndActive;
      }

      if (mountedRef.current) {
        setActiveDrag(null);
        setOverTarget(null);
      }

      if (notifyCancel && current?.phase === 'dragging') {
        optionsRef.current.onCancel?.(current.item);
      }
    },
    [clearLongPressTimer],
  );

  const cancelDrag = useCallback(() => {
    endSession(true);
  }, [endSession]);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      endSession(false);
      clearClickSuppressor();
    };
  }, [endSession, clearClickSuppressor]);

  const startPointerDrag = useCallback(
    (event: ReactPointerEvent<HTMLElement>, item: TItem, preview: PointerDragPreview) => {
      if (disabled || sessionRef.current) return;
      if (event.isPrimary === false) return;
      if (event.pointerType === 'mouse' && event.button !== 0) return;
      if (isInteractiveFormTarget(event.target)) return;
      if (optionsRef.current.shouldIgnoreStart?.(event)) return;

      const sourceEl = event.currentTarget;
      const rect = sourceEl.getBoundingClientRect();
      const startX = event.clientX;
      const startY = event.clientY;
      const width = rect.width > 0 ? Math.min(rect.width, 280) : 200;
      const offsetX =
        rect.width > 0 ? Math.max(8, Math.min(startX - rect.left, width - 8)) : 16;
      const offsetY =
        rect.height > 0 ? Math.max(8, Math.min(startY - rect.top, Math.min(rect.height, 44))) : 16;

      const session: PendingSession<TItem> = {
        phase: 'pending',
        item,
        label: preview.label,
        meta: preview.meta,
        pointerId: event.pointerId,
        pointerType: event.pointerType || 'mouse',
        startX,
        startY,
        lastX: startX,
        lastY: startY,
        offsetX,
        offsetY,
        width,
        sourceEl,
        captured: false,
        overTarget: null,
      };
      sessionRef.current = session;

      const activate = (clientX: number, clientY: number) => {
        if (sessionRef.current !== session || session.phase !== 'pending') return;
        clearLongPressTimer();
        session.phase = 'dragging';
        session.lastX = clientX;
        session.lastY = clientY;

        try {
          if (typeof session.sourceEl.setPointerCapture === 'function') {
            session.sourceEl.setPointerCapture(session.pointerId);
            session.captured = true;
          }
        } catch {
          session.captured = false;
        }

        if (typeof document !== 'undefined') {
          document.documentElement.dataset.dndActive = 'true';
        }

        if (session.pointerType === 'touch' && typeof navigator !== 'undefined') {
          try {
            navigator.vibrate?.(15);
          } catch {
            // Haptics are optional.
          }
        }

        const initialTarget = optionsRef.current.resolveDropTarget(clientX, clientY, session.item);
        session.overTarget = initialTarget;

        if (mountedRef.current) {
          setActiveDrag({
            item: session.item,
            label: session.label,
            meta: session.meta,
            pointerType: session.pointerType,
            x: clientX,
            y: clientY,
            offsetX: session.offsetX,
            offsetY: session.offsetY,
            width: session.width,
          });
          setOverTarget(initialTarget);
        }
        optionsRef.current.onDragStart?.(session.item);
      };

      const onPointerMove = (ev: PointerEvent) => {
        if (sessionRef.current !== session || ev.pointerId !== session.pointerId) return;
        const cx = ev.clientX;
        const cy = ev.clientY;

        if (session.phase === 'pending') {
          const dist = Math.hypot(cx - session.startX, cy - session.startY);
          if (session.pointerType === 'touch') {
            if (dist > touchScrollCancelPx) {
              endSession(false);
            }
            return;
          }
          if (session.pointerType === 'mouse' && ev.buttons === 0) {
            endSession(false);
            return;
          }
          if (dist >= dragThresholdPx) {
            ev.preventDefault();
            activate(cx, cy);
          }
          return;
        }

        // Active drag
        if (session.pointerType === 'mouse' && ev.buttons === 0) {
          endSession(true);
          return;
        }
        ev.preventDefault();
        session.lastX = cx;
        session.lastY = cy;
        const scroller = optionsRef.current.autoScrollContainer?.();
        if (scroller && scroller.scrollWidth > scroller.clientWidth) {
          const scRect = scroller.getBoundingClientRect();
          if (scRect.width > 0) {
            const edge = 44;
            if (cx > scRect.right - edge) scroller.scrollLeft += 18;
            else if (cx < scRect.left + edge) scroller.scrollLeft -= 18;
          }
        }
        const nextTarget = optionsRef.current.resolveDropTarget(cx, cy, session.item);
        if (mountedRef.current) {
          setActiveDrag((prev) => (prev ? { ...prev, x: cx, y: cy } : prev));
          if (!Object.is(session.overTarget, nextTarget)) {
            session.overTarget = nextTarget;
            setOverTarget(nextTarget);
          }
        }
      };

      const onPointerUp = (ev: PointerEvent) => {
        if (sessionRef.current !== session || ev.pointerId !== session.pointerId) return;
        if (session.phase !== 'dragging') {
          endSession(false);
          return;
        }
        const useLast =
          ev.clientX === 0 && ev.clientY === 0 && (session.lastX !== 0 || session.lastY !== 0);
        const fx = useLast ? session.lastX : ev.clientX;
        const fy = useLast ? session.lastY : ev.clientY;
        const dropTarget = optionsRef.current.resolveDropTarget(fx, fy, session.item);
        const draggedItem = session.item;
        const dragSource = session.sourceEl;

        installClickSuppressor(dragSource);
        endSession(false);

        if (dropTarget !== null) {
          optionsRef.current.onDrop(draggedItem, dropTarget);
        } else {
          optionsRef.current.onCancel?.(draggedItem);
        }
      };

      const onPointerCancel = (ev: PointerEvent) => {
        if (sessionRef.current !== session || ev.pointerId !== session.pointerId) return;
        const wasDragging = session.phase === 'dragging';
        endSession(wasDragging);
      };

      const onWindowPointerDown = (ev: PointerEvent) => {
        if (sessionRef.current !== session) return;
        if (ev.pointerId !== session.pointerId) {
          // Second finger / multi-touch gesture: cancel cleanly.
          endSession(session.phase === 'dragging');
        }
      };

      const onScroll = () => {
        if (sessionRef.current !== session) return;
        if (session.phase === 'pending' && session.pointerType === 'touch') {
          endSession(false);
        }
      };

      const onTouchMove = (ev: TouchEvent) => {
        if (sessionRef.current !== session) return;
        if (session.phase === 'dragging' && session.pointerType === 'touch' && ev.cancelable) {
          ev.preventDefault();
        }
      };

      const onContextMenu = (ev: MouseEvent) => {
        if (sessionRef.current !== session) return;
        if (session.phase === 'dragging') {
          ev.preventDefault();
        }
      };

      const onKeyDown = (ev: KeyboardEvent) => {
        if (sessionRef.current !== session) return;
        if (ev.key === 'Escape' && session.phase === 'dragging') {
          ev.preventDefault();
          ev.stopPropagation();
          endSession(true);
        }
      };

      const onBlur = () => {
        if (sessionRef.current !== session) return;
        endSession(session.phase === 'dragging');
      };

      const onVisibilityChange = () => {
        if (sessionRef.current !== session) return;
        if (document.hidden) {
          endSession(session.phase === 'dragging');
        }
      };

      window.addEventListener('pointermove', onPointerMove, { passive: false });
      window.addEventListener('pointerup', onPointerUp);
      window.addEventListener('pointercancel', onPointerCancel);
      window.addEventListener('pointerdown', onWindowPointerDown, true);
      window.addEventListener('scroll', onScroll, { capture: true, passive: true });
      window.addEventListener('touchmove', onTouchMove, { capture: true, passive: false });
      window.addEventListener('contextmenu', onContextMenu, true);
      window.addEventListener('keydown', onKeyDown, true);
      window.addEventListener('blur', onBlur);
      document.addEventListener('visibilitychange', onVisibilityChange);

      detachListenersRef.current = () => {
        window.removeEventListener('pointermove', onPointerMove);
        window.removeEventListener('pointerup', onPointerUp);
        window.removeEventListener('pointercancel', onPointerCancel);
        window.removeEventListener('pointerdown', onWindowPointerDown, true);
        window.removeEventListener('scroll', onScroll, true);
        window.removeEventListener('touchmove', onTouchMove, true);
        window.removeEventListener('contextmenu', onContextMenu, true);
        window.removeEventListener('keydown', onKeyDown, true);
        window.removeEventListener('blur', onBlur);
        document.removeEventListener('visibilitychange', onVisibilityChange);
      };

      if (session.pointerType === 'touch') {
        longPressTimerRef.current = window.setTimeout(() => {
          activate(session.lastX, session.lastY);
        }, touchDelayMs);
      }
    },
    [
      disabled,
      dragThresholdPx,
      touchDelayMs,
      touchScrollCancelPx,
      clearLongPressTimer,
      endSession,
      installClickSuppressor,
    ],
  );

  return {
    activeDrag,
    overTarget,
    isDragging: activeDrag !== null,
    startPointerDrag,
    cancelDrag,
  };
}
