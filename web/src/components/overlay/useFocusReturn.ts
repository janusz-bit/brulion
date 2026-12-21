import { useLayoutEffect, useRef, type RefObject } from 'react';

/**
 * Remembers where the focus was when an overlay opened and gives it back when the overlay closes
 * (or unmounts): to `returnFocusTo` when given (the right-clicked row of a context menu), else to
 * the element focused at open. The focus is given back only when that element is still in the
 * document and the focus is inside the overlay or nowhere (`body`) — a user who clicked elsewhere
 * keeps their new focus, and a trigger that was unmounted (a row scrolled away) is not refocused.
 *
 * The same contract `Modal` has always kept; `Modal`, `Popover`, `Menu` share this one hook.
 */
export function useFocusReturn(
  open: boolean,
  surfaceRef: RefObject<HTMLElement | null>,
  returnFocusTo?: HTMLElement | null,
): void {
  const returnRef = useRef<HTMLElement | null>(null);
  const explicitRef = useRef<HTMLElement | null | undefined>(returnFocusTo);
  explicitRef.current = returnFocusTo;

  // A layout effect: it records the focus before any child's effect moves it into the surface.
  useLayoutEffect(() => {
    if (!open || typeof document === 'undefined') return;
    const surface = surfaceRef.current;
    const active = document.activeElement;
    const explicit = explicitRef.current;
    returnRef.current =
      explicit ??
      (active instanceof HTMLElement && active !== document.body && !surface?.contains(active)
        ? active
        : null);

    return () => {
      const target = returnRef.current;
      returnRef.current = null;
      if (!target || !target.isConnected) return;
      const current = document.activeElement;
      // `surface` was captured at open: after unmount `surfaceRef.current` is already null.
      if (
        current === null ||
        current === document.body ||
        (surface !== null && surface.contains(current)) ||
        (current instanceof HTMLElement && !current.isConnected)
      ) {
        target.focus();
      }
    };
  }, [open, surfaceRef]);
}
