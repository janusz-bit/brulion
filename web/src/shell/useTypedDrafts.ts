// The fields whose text outlives their view: a message to an agent and a new task. What they hold is
// in `sessionDrafts`; behind the app's lock they show nothing of it.
import { useCallback, useEffect, useRef, useSyncExternalStore } from 'react';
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
import { draftSave } from './draftFlush';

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
 * Something is being sent: whoever waits for what is typed (a quit, a lock) waits for its answer,
 * and asks then about what is still here. Answers how to say that it is settled.
 */
export function holdQuitFor(): () => void {
  let settle!: () => void;
  draftSave(new Promise<void>((resolve) => (settle = resolve)));
  return settle;
}

/**
 * For the time a thread is being started: once it is there, it takes what stands in the start field
 * of its project by then, and in that of all projects where no filter was on. Answers how to stop
 * waiting for it.
 */
export function takeStartFieldAlong(vaultPath: string): () => void {
  const { agentThreads, activeProjectFilter } = useAppStore.getState();
  const known = new Set(agentThreads.map((th) => th.id));
  const stop = useAppStore.subscribe((state) => {
    const { activeThreadId } = state;
    if (state.vaultPath !== vaultPath || !activeThreadId || known.has(activeThreadId)) return;
    const thread = state.agentThreads.find((th) => th.id === activeThreadId);
    if (!thread) return;
    stop();
    for (const project of [thread.project, ...(activeProjectFilter === null ? [''] : [])]) {
      movePromptDraft(
        { of: 'start', vaultPath, project },
        { of: 'thread', vaultPath, threadId: thread.id },
        thread.title,
      );
    }
  });
  return stop;
}

/**
 * Whether the thread of the notebook `vaultPath` is no more, for a text that would go back into its
 * field. `false` where that cannot be told: a text kept for nothing is better than one dropped.
 */
export async function isThreadGone(vaultPath: string, threadId: string): Promise<boolean> {
  const { client } = useAppStore.getState();
  const isThere = (threads: { id: string }[]) => threads.some((th) => th.id === threadId);
  const isOpen = () => useAppStore.getState().vaultPath === vaultPath;
  if (!client || !isOpen() || isThere(useAppStore.getState().agentThreads)) return false;
  try {
    const { threads } = await client.call('agents.list', {});
    return isOpen() && !isThere(threads);
  } catch {
    return false;
  }
}

const NEW_TASK_LOCKED: NewTaskDraft = { text: '', due: 'today', reminder: null };

/**
 * The field for a new task. A day or a reminder chosen with nothing typed goes with the view.
 * `added`: the task typed as `sent` is in its file now.
 */
export function useNewTaskDraft() {
  const vaultPath = useAppStore((s) => s.vaultPath);
  const isLocked = useAppStore((s) => s.lockStatus.locked);
  const draft = useSyncExternalStore(watchFieldDrafts, () => getNewTaskDraft(vaultPath));
  const isShown = useRef(true);
  const forgetIfEmpty = useCallback(() => {
    if (getNewTaskDraft(vaultPath).text === '') forgetNewTaskDraft(vaultPath);
  }, [vaultPath]);
  useEffect(() => {
    isShown.current = true;
    return () => {
      isShown.current = false;
      forgetIfEmpty();
    };
  }, [forgetIfEmpty]);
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
  const added = useCallback(
    (sent: string) => {
      // (What was typed while it was being added stays.)
      updateNewTaskDraft(vaultPath, (now) => ({
        text: textAfterSend(now.text, sent),
        reminder: null,
      }));
      // (The view that was left while it was added has said goodbye already.)
      if (!isShown.current) forgetIfEmpty();
    },
    [vaultPath, forgetIfEmpty],
  );
  return { ...(isLocked ? NEW_TASK_LOCKED : draft), vaultPath, setText, setDue, setReminder, added };
}
