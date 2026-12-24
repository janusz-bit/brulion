// The fields whose text outlives their view: a message to an agent and a new task. What they hold is
// in `sessionDrafts`; behind the app's lock they show nothing of it.
import { useCallback, useEffect, useSyncExternalStore } from 'react';
import { useAppStore } from '@/store/appStore';
import type { ComposerPicture } from '@/views/remotePictures';
import {
  forgetNewTaskDraft,
  getNewTaskDraft,
  getPromptDraft,
  isPromptOnItsWay,
  movePromptDraft,
  promptKey,
  updateNewTaskDraft,
  updatePromptDraft,
  watchFieldDrafts,
  type NewTaskDraft,
  type PromptPlace,
} from './sessionDrafts';

const NO_PICTURES: ComposerPicture[] = [];

/**
 * The composer's text once `sent` has left: what was typed after it while it was being sent stays
 * (an edit of the sent words themselves keeps the whole text).
 */
export function textAfterSend(current: string, sent: string): string {
  if (current === sent) return '';
  if (sent && current.startsWith(sent)) return current.slice(sent.length).replace(/^\s+/, '');
  return current;
}

/**
 * The text and the pictures of the composer at `place`. The setters write to that place also when
 * they are called after the field has gone on to another one: a send that was refused puts its text
 * back where it came from. `name`: what a quit's question calls it.
 */
export function usePromptDraft(place: PromptPlace, name = '') {
  const isLocked = useAppStore((s) => s.lockStatus.locked);
  const draft = useSyncExternalStore(watchFieldDrafts, () => getPromptDraft(place));
  const isOnItsWay = useSyncExternalStore(watchFieldDrafts, () => isPromptOnItsWay(place));
  const key = promptKey(place);
  const setText = useCallback(
    (next: string | ((now: string) => string)) =>
      updatePromptDraft(place, (now) => ({
        text: typeof next === 'function' ? next(now.text) : next,
        name,
      })),
    // (`key` says all there is to `place`, which is another object each time.)
    [key, name],
  );
  const setPictures = useCallback(
    (next: (now: ComposerPicture[]) => ComposerPicture[]) =>
      updatePromptDraft(place, (now) => ({ pictures: next(now.pictures), name })),
    [key, name],
  );
  return {
    text: isLocked ? '' : draft.text,
    pictures: isLocked ? NO_PICTURES : draft.pictures,
    isOnItsWay,
    setText,
    setPictures,
  };
}

/**
 * For the time a thread is being started: once it is there, it takes what stands in the start field
 * of the notebook by then. Answers how to stop waiting for it.
 */
export function takeStartFieldAlong(vaultPath: string): () => void {
  const known = new Set(useAppStore.getState().agentThreads.map((th) => th.id));
  const stop = useAppStore.subscribe((state) => {
    const { activeThreadId } = state;
    if (state.vaultPath !== vaultPath || !activeThreadId || known.has(activeThreadId)) return;
    stop();
    movePromptDraft(
      { of: 'thread', vaultPath, threadId: '' },
      { of: 'thread', vaultPath, threadId: activeThreadId },
      state.agentThreads.find((th) => th.id === activeThreadId)?.title ?? '',
    );
  });
  return stop;
}

const NEW_TASK_LOCKED: NewTaskDraft = { text: '', due: 'today', reminder: null };

/** The field for a new task. A day or a reminder chosen with nothing typed goes with the view. */
export function useNewTaskDraft() {
  const vaultPath = useAppStore((s) => s.vaultPath);
  const isLocked = useAppStore((s) => s.lockStatus.locked);
  const draft = useSyncExternalStore(watchFieldDrafts, () => getNewTaskDraft(vaultPath));
  useEffect(
    () => () => {
      if (getNewTaskDraft(vaultPath).text === '') forgetNewTaskDraft(vaultPath);
    },
    [vaultPath],
  );
  const setText = useCallback(
    (next: string | ((now: string) => string)) =>
      updateNewTaskDraft(vaultPath, (now) => ({
        text: typeof next === 'function' ? next(now.text) : next,
      })),
    [vaultPath],
  );
  const setDue = useCallback(
    (next: (now: NewTaskDraft['due']) => NewTaskDraft['due']) =>
      updateNewTaskDraft(vaultPath, (now) => ({ due: next(now.due) })),
    [vaultPath],
  );
  const setReminder = useCallback(
    (reminder: string | null) => updateNewTaskDraft(vaultPath, () => ({ reminder })),
    [vaultPath],
  );
  return { ...(isLocked ? NEW_TASK_LOCKED : draft), setText, setDue, setReminder };
}
