import { useCallback, useRef, useState, type RefObject } from 'react';

/**
 * What a gesture is drawing: `now` for the handlers, `shown` for the page. React draws the moves of a
 * pointer a moment after them, so a handler that went on from what is `shown` would leave out the
 * moves since, and a release right after the last one would end the stroke short of it.
 */
export function useDrawnState<T>(
  initial: T,
): [shown: T, now: Readonly<RefObject<T>>, set: (next: T) => void] {
  const now = useRef(initial);
  const [shown, show] = useState(initial);
  const set = useCallback((next: T) => {
    now.current = next;
    show(next);
  }, []);
  return [shown, now, set];
}
