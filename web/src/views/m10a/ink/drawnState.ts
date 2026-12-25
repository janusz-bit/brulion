import { useCallback, useRef, useState, type RefObject } from 'react';
import type { DrawingElementDto } from '@/rpc';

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

/** Whether `drawn` is a press alone: its pointer did not go `least` units anywhere. */
export function isPressAlone(drawn: DrawingElementDto, least: number): boolean {
  if (drawn.kind === 'freedraw') {
    const { x, y } = drawn.points[0] ?? drawn;
    return drawn.points.every((at) => Math.hypot(at.x - x, at.y - y) < least);
  }
  return Math.abs(drawn.width) < least && Math.abs(drawn.height) < least;
}

/** Elements that the pointer moves, turns or scales: as they were (`snapshot`) until it has moved. */
export interface Transform {
  snapshot: DrawingElementDto[];
  hasMoved?: boolean;
}

/** The undo steps up to `index` after a transform of its elements, which are at `index` by now. */
export function stepsAfter(
  { snapshot }: Transform,
  history: DrawingElementDto[][],
  index: number,
): DrawingElementDto[][] {
  return [...history.slice(0, index), snapshot, history[index] ?? snapshot].slice(-100);
}
