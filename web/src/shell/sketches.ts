/**
 * The sketches of the Canvas view's board, one after another: "Clear" begins the next one, which has a
 * file of its own, and "Undo" brings the one before back, with its file. The steps of all of them are
 * in one history. What is here outlives the view, as the draft with that history does.
 */
import type { DrawingElementDto } from '@/rpc';
import type { DrawingFileVersion, DrawingFormat } from './drawingFile';
import type { InkBackdrop, InkPaper } from '@/views/m10a/ink/InkControls';
import type { DrawingBaselineSnapshot } from './sessionDrafts';

/** What a sketch is on and is saved to, and what it is compared with. */
export interface SketchFile {
  savedFile: DrawingFileVersion | null;
  baseline: DrawingBaselineSnapshot;
  target: { filePath: string; format: DrawingFormat };
  paper: InkPaper;
  paperSpacing: number;
  backdrop: InkBackdrop | null;
}

let last = 0;
/** The steps that "Clear" made, with the sketch each begins. */
const begins = new WeakMap<readonly DrawingElementDto[], number>();
/** The sketches that are not on the board. */
const files = new Map<number, SketchFile>();
/** Of each draft: the sketch its history begins with, and the one on the board. */
const boards = new Map<string, { first: number; shown: number }>();

/** The board of the draft starts over: with another sketch. */
export function startSketches(draftId: string): void {
  last += 1;
  boards.set(draftId, { first: last, shown: last });
}

/** The step of "Clear": no strokes, and the next sketch from there on. */
export function clearedStep(): DrawingElementDto[] {
  const step: DrawingElementDto[] = [];
  last += 1;
  begins.set(step, last);
  return step;
}

/** The sketch on the board: a save of one is no save of another. */
export function shownSketch(draftId: string): number {
  return boards.get(draftId)?.shown ?? 0;
}

/** Which sketch the step at `index` is of. */
export function sketchOfStep(
  draftId: string,
  history: readonly DrawingElementDto[][],
  index: number,
): number {
  for (let at = Math.min(index, history.length - 1); at >= 0; at -= 1) {
    const sketch = begins.get(history[at]!);
    if (sketch !== undefined) return sketch;
  }
  return boards.get(draftId)?.first ?? 0;
}

/** The history has become too long for `step`, which was its first one. */
export function dropFirstStep(draftId: string, step: readonly DrawingElementDto[]): void {
  const board = boards.get(draftId);
  const sketch = begins.get(step);
  if (board && sketch !== undefined) board.first = sketch;
}

/** Puts `sketch` on the board in place of the one there, whose file is `file`; its own, if it has one. */
export function turnToSketch(draftId: string, sketch: number, file: SketchFile): SketchFile | null {
  const board = boards.get(draftId);
  if (!board) return null;
  files.set(board.shown, file);
  board.shown = sketch;
  const its = files.get(sketch) ?? null;
  files.delete(sketch);
  return its;
}

/** A save of a sketch that is not on the board has ended. `targetFor`: where it goes from now on. */
export function sketchWasSaved(
  sketch: number,
  {
    targetFor,
    ...saved
  }: Pick<SketchFile, 'savedFile' | 'baseline'> & {
    targetFor: (now: SketchFile['target']) => SketchFile['target'];
  },
): void {
  const file = files.get(sketch);
  if (file) files.set(sketch, { ...file, ...saved, target: targetFor(file.target) });
}

/** The file of a sketch that is not on the board is not known any more: its next save makes one. */
export function sketchBaseGone(sketch: number): void {
  const file = files.get(sketch);
  if (file) files.set(sketch, { ...file, savedFile: null });
}
