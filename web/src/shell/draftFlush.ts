/**
 * Saving what is typed and not handed over yet, on demand.
 *
 * A block's text is saved when the caret leaves it (docs/TAURI.md "What is typed is never
 * dropped"). Some moments leave no time for that: the app quits, a part of the window fails
 * to render and is replaced (`ErrorBoundary`), or the files themselves are about to be changed (a
 * replace in the whole notebook, its undo). Whoever sees such a moment calls
 * `flushActiveEdits()`: every block editor on screen, the "add a block" row, the fields of
 * `useTypedField` and the Source editors hand their text to the shell at once — the call itself is
 * synchronous, the saves it starts are returned for a caller that can wait for them. An app going
 * to the background calls `saveOpenFields()`: the same, with the fields left as they are.
 *
 * A draft whose own button saves it is not saved by this; a save of it that is on its way already
 * (`draftSave`) is among the answered ones.
 *
 * A listener gives a promise only for text that is not in its file yet: a save it starts, or the
 * one already on its way (not a second one of the same text). It handles that save's failure
 * itself, by telling or logging it, because most callers never look at the answer.
 *
 * A note's window that may close with its notebook asks for `unsavedTexts()` then: what is on the
 * screen, or was left there a moment ago and is not in the note yet.
 */
import type { ToastItem } from '@/components';

/** The window event block editors listen to; its `detail.promises` collects the saves started. */
export const FLUSH_ACTIVE_EDIT_EVENT = 'brulion:flush-active-edit';

export interface FlushActiveEditDetail {
  promises: Promise<unknown>[];
  /**
   * The fields stay open and are typed into again (`saveOpenFields`): each keeps its text, its
   * caret and a composition, what is typed next is made from the text saved now, and a text that
   * cannot be saved as it is stays a draft without a message.
   */
  keepOpen?: boolean;
}

/** The saves of drafts on their way (`draftSave`). */
const draftSaves = new Set<Promise<unknown>>();

/**
 * A draft (a drawing, a comment, a note on a PDF) is being saved by its button: `save` settles once
 * its answer is taken over, the draft gone or still there. Whoever waits for what is typed waits for
 * it as well, so that nobody is asked about work that is as good as saved.
 */
export function draftSave(save: Promise<unknown>): void {
  draftSaves.add(save);
  const isOver = () => draftSaves.delete(save);
  save.then(isOver, isOver);
}

/** The messages to agents on their way (`sendOnItsWay`). */
const sends = new Set<Promise<unknown>>();

/**
 * A message is being sent to an agent, which may take as long as the agent needs to start or the
 * other computer to answer. Only a quit waits for it (`sendsOnTheirWay`). A lock, a replace and
 * another notebook go at once: one that cannot go on after that is refused, and back in its field.
 */
export function sendOnItsWay(send: Promise<unknown>): void {
  sends.add(send);
  const isOver = () => sends.delete(send);
  send.then(isOver, isOver);
}

/** The messages that have not been answered yet. */
export function sendsOnTheirWay(): Promise<unknown>[] {
  return [...sends];
}

/** The saves of drafts that have not answered yet. */
export function draftSavesOnTheirWay(): Promise<unknown>[] {
  return [...draftSaves];
}

/** The texts on their way to a note that no field shows any more, by their saves. */
const leftTexts = new Map<Promise<unknown>, () => string | null>();

/**
 * `text` was typed into a field that is left, or gone with its view, and `save` puts it into the
 * note: whoever waits for what is typed waits for that too, and until it has settled the text is an
 * unsaved one. (`null`: a field shows it after all, or a newer save has it.)
 */
export function textOnItsWay(save: Promise<unknown>, text: () => string | null): void {
  leftTexts.set(save, text);
  const isOver = () => leftTexts.delete(save);
  save.then(isOver, isOver);
}

/** Resolves once every text on its way from a field that was left is answered (`textOnItsWay`). */
export async function leftTextsAnswered(): Promise<void> {
  while (leftTexts.size > 0) await Promise.allSettled(leftTexts.keys());
}

/**
 * Tells every editor holding unsaved text to save it now. Returns the saves that were started or
 * are on their way (none when every text is in its file). Never throws: a listener that fails is
 * left to the next save.
 */
export function flushActiveEdits(): Promise<unknown>[] {
  return askEditors({});
}

/**
 * The app goes to the background, and the person may come back to the field they left or never
 * (Android ends the process without a word): as `flushActiveEdits`, with every field left open as it
 * is (`FlushActiveEditDetail.keepOpen`).
 */
export function saveOpenFields(): Promise<unknown>[] {
  return askEditors({ keepOpen: true });
}

function askEditors(how: Pick<FlushActiveEditDetail, 'keepOpen'>): Promise<unknown>[] {
  const promises = [...draftSavesOnTheirWay(), ...leftTexts.keys()];
  if (typeof window === 'undefined' || typeof window.dispatchEvent !== 'function') {
    return promises;
  }
  try {
    window.dispatchEvent(
      new CustomEvent<FlushActiveEditDetail>(FLUSH_ACTIVE_EDIT_EVENT, {
        detail: { promises, ...how },
      }),
    );
  } catch {
    // An editor that could not hand its text over keeps it for its own save.
  }
  return promises;
}

/** The window event that asks for the texts no save has put into the note; `detail.texts` collects them. */
export const UNSAVED_TEXT_EVENT = 'brulion:unsaved-text';

export interface UnsavedTextDetail {
  texts: string[];
}

/**
 * What the editors on the screen hold and the note does not (a text that was deleted: an empty one),
 * and what is on its way from fields that were left (`textOnItsWay`).
 */
export function unsavedTexts(): string[] {
  const texts: string[] = [];
  window.dispatchEvent(
    new CustomEvent<UnsavedTextDetail>(UNSAVED_TEXT_EVENT, { detail: { texts } }),
  );
  for (const left of leftTexts.values()) {
    const text = left();
    if (text !== null && !texts.some((other) => other.includes(text))) texts.push(text);
  }
  return texts;
}

/** The ids of the messages that hold a text no editor has any more (`useSayNotSaved`). */
export const NOT_SAVED_TOAST = 'draft-not-saved-';

/** Whether the message with this id is one of them. */
export function isNotSavedToast({ id }: { id: string }): boolean {
  return id.startsWith(NOT_SAVED_TOAST);
}

/**
 * Whether the message holds a text that nothing else has any more. (One of an encrypted note only
 * says that the text is lost, once its key is gone.)
 */
export function holdsNotSavedText(toast: ToastItem): boolean {
  return isNotSavedToast(toast) && Boolean(toast.onAction ?? toast.secret);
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
