import {
  forgetDrawingDraftBase,
  settleSavedDrawingDraft,
  type SavedDrawing,
} from './sessionDrafts';

/** How a save of a board's work ended; `baseGone`: the shell no longer has the version the work
 * was made from (`drawing_base_unknown`). */
export type DrawingSaveEnd = { saved: SavedDrawing } | { error: string; baseGone: boolean };

/** The drafts a save of which is on its way. */
const running = new Set<string>();
const watchers = new Set<() => void>();
const boards = new Set<(draftId: string, end: DrawingSaveEnd) => boolean>();

export function isDrawingSaveRunning(draftId: string | null): boolean {
  return draftId !== null && running.has(draftId);
}

/** For `useSyncExternalStore`: called when a save starts or ends. */
export function watchDrawingSaves(watcher: () => void): () => void {
  watchers.add(watcher);
  return () => watchers.delete(watcher);
}

/**
 * Tells a board how a save ended, whichever board began it: one put aside and opened again while
 * its save was on its way is another one. The board answers whether it shows that draft.
 */
export function onDrawingSaveEnd(
  board: (draftId: string, end: DrawingSaveEnd) => boolean,
): () => void {
  boards.add(board);
  return () => boards.delete(board);
}

export function startDrawingSave(draftId: string): void {
  running.add(draftId);
  for (const watcher of watchers) watcher();
}

/** The save of `draftId` ended (`null`: nothing was sent). Answers whether a board shows it. */
export function endDrawingSave(draftId: string, end: DrawingSaveEnd | null): boolean {
  running.delete(draftId);
  let shown = false;
  if (end) {
    if ('saved' in end) settleSavedDrawingDraft(draftId, end.saved);
    else if (end.baseGone) forgetDrawingDraftBase(draftId);
    for (const board of boards) shown = board(draftId, end) || shown;
  }
  for (const watcher of watchers) watcher();
  return shown;
}
