/**
 * Saving what is typed and not handed over yet, on demand.
 *
 * A block's text is saved when the caret leaves it (docs/TAURI.md "What is typed is never
 * dropped"). Some moments leave no time for that: the app quits, a part of the window fails
 * to render and is replaced (`ErrorBoundary`), or the files themselves are about to be changed (a
 * replace in the whole notebook, its undo). Whoever sees such a moment calls
 * `flushActiveEdits()`: every block editor on screen, the "add a block" row and the Source
 * editors hand their text to the shell at once — the call itself is synchronous, the saves it starts are returned for a
 * caller that can wait for them.
 */

/** The window event block editors listen to; its `detail.promises` collects the saves started. */
export const FLUSH_ACTIVE_EDIT_EVENT = 'brulion:flush-active-edit';

export interface FlushActiveEditDetail {
  promises: Promise<unknown>[];
}

/**
 * Tells every editor holding unsaved text to save it now. Returns the saves that were started
 * (none when nothing was dirty). Never throws: a listener that fails is left to the next save.
 */
export function flushActiveEdits(): Promise<unknown>[] {
  const promises: Promise<unknown>[] = [];
  if (typeof window === 'undefined' || typeof window.dispatchEvent !== 'function') {
    return promises;
  }
  try {
    window.dispatchEvent(
      new CustomEvent<FlushActiveEditDetail>(FLUSH_ACTIVE_EDIT_EVENT, { detail: { promises } }),
    );
  } catch {
    // An editor that could not hand its text over keeps it for its own save.
  }
  return promises;
}

/** Resolves when `promises` settled, or after `ms` — whichever comes first. */
export function settleWithin(promises: Promise<unknown>[], ms: number): Promise<void> {
  if (promises.length === 0) return Promise.resolve();
  return Promise.race([
    Promise.allSettled(promises).then(() => undefined),
    new Promise<void>((resolve) => {
      setTimeout(resolve, ms);
    }),
  ]);
}
