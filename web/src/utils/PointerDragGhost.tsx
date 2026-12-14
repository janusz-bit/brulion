import type { CSSProperties } from 'react';
import { createPortal } from 'react-dom';
import type { ActivePointerDrag } from './pointerDnd';

export interface PointerDragGhostProps<TItem> {
  drag: ActivePointerDrag<TItem> | null;
  /** Optional target hint badge shown alongside the dragged title (e.g. destination column or date). */
  targetHint?: string | null;
}

/**
 * Floating drag preview rendered into `document.body` so overflow-clipped views (kanban boards,
 * calendar grids) never clip the lifted card/pill. Styled strictly with Nocny 2 float tokens.
 */
export function PointerDragGhost<TItem>({ drag, targetHint }: PointerDragGhostProps<TItem>) {
  if (!drag || typeof document === 'undefined') return null;

  const width = Math.max(120, Math.min(drag.width, 280));
  const rawLeft = drag.x - drag.offsetX;
  const rawTop = drag.y - drag.offsetY;
  const maxLeft = typeof window !== 'undefined' ? Math.max(8, window.innerWidth - width - 8) : rawLeft;
  const maxTop = typeof window !== 'undefined' ? Math.max(8, window.innerHeight - 48) : rawTop;
  const left = Math.max(8, Math.min(rawLeft, maxLeft));
  const top = Math.max(8, Math.min(rawTop, maxTop));

  const style: CSSProperties = {
    width: `${Math.round(width)}px`,
    transform: `translate3d(${Math.round(left)}px, ${Math.round(top)}px, 0)`,
  };

  return createPortal(
    <div
      className="pointer-dnd-ghost"
      data-dnd-ghost="true"
      data-testid="pointer-drag-ghost"
      aria-hidden="true"
      style={style}
    >
      <span className="pointer-dnd-ghost__label">{drag.label}</span>
      {targetHint || drag.meta ? (
        <span className="pointer-dnd-ghost__meta voice-meta">{targetHint || drag.meta}</span>
      ) : null}
    </div>,
    document.body,
  );
}
