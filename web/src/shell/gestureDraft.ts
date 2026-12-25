import type { DrawingElementDto } from '@/rpc';
import { stepsAfter, type Transform } from '@/views/m10a/ink/drawnState';
import {
  deleteDrawingDraft,
  isDrawingWorkDirty,
  putDrawingDraft,
  type DrawingDraft,
} from './sessionDrafts';
import { dropFirstStep } from './sketches';

/** What a board holds, as its draft has it. */
export type BoardWork = Omit<DrawingDraft, 'changedAtMs'>;

/**
 * A board goes away while a pointer is at it: what that one has `drawn`, or moved (`transform`), is a
 * step in the draft of `work`, as it stands. There is no draft when that leaves nothing unsaved.
 */
export function keepGestureInDraft(
  work: BoardWork,
  drawn: DrawingElementDto | null,
  transform: Transform | null,
): void {
  const { history, historyIndex } = work;
  let steps: DrawingElementDto[][];
  if (transform?.hasMoved) {
    steps = stepsAfter(transform, history, historyIndex);
  } else if (drawn) {
    const step = [...(history[historyIndex] ?? []), drawn];
    steps = [...history.slice(0, historyIndex + 1), step].slice(-100);
  } else {
    return;
  }
  if (isDrawingWorkDirty({ ...work, elements: steps.at(-1)! }, work.baseline)) {
    if (history[0] && steps[0] !== history[0]) dropFirstStep(work.draftId, history[0]);
    putDrawingDraft({ ...work, history: steps, historyIndex: steps.length - 1 });
  } else {
    deleteDrawingDraft(work.draftId);
  }
}
