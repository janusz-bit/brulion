// The fields whose text outlives their view: a message to an agent and a new task. What they hold is
// in `sessionDrafts`; behind the app's lock they show nothing of it.
import { useCallback, useEffect, useRef, useSyncExternalStore } from 'react';
import type { AgentThread } from '@/rpc';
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
import { draftSave, sendOnItsWay } from './draftFlush';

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
 * Something is being sent: a quit waits for its answer, and asks then about what is still here.
 * `inNotebook`: it is written into the notebook, so whatever waits for the saves of drafts (a lock,
 * another notebook) waits for it, too. Answers how to say that it is settled.
 */
export function holdQuitFor({ inNotebook = false } = {}): () => void {
  let settle!: () => void;
  const answered = new Promise<void>((resolve) => (settle = resolve));
  if (inNotebook) draftSave(answered);
  else sendOnItsWay(answered);
  return settle;
}

/**
 * For a thread that is about to be made for `project`, with `message` as its first one (empty: with
 * none). Once it is there it takes what stands in the start field of that project, and in that of
 * all projects where no filter is on now. Each start waits for a thread of its own: it is on the
 * screen, of that project and with no other message, before the call knows its id (the typing goes
 * on there), and `onThread` says which it was where that did not show it. `stop` ends the wait.
 */
export function takeStartFieldAlong(vaultPath: string, project: string, message: string) {
  const { agentThreads, activeProjectFilter } = useAppStore.getState();
  const known = new Set(agentThreads.map((th) => th.id));
  const starts = activeProjectFilter === null ? [project, ''] : [project];
  let isTaken = false;
  const threadOf = (threadId: string) =>
    useAppStore.getState().agentThreads.find((th) => th.id === threadId);
  // (Another one may come up meanwhile: from the command line, another device or window.)
  const isOwn = (thread: AgentThread) =>
    thread.project === project &&
    thread.messages.every(({ role, text }) => role !== 'user' || text.trim() === message.trim());
  const onThread = (threadId: string) => {
    const thread = threadOf(threadId);
    if (isTaken || useAppStore.getState().vaultPath !== vaultPath || !thread) return;
    isTaken = true;
    stop();
    for (const start of starts) {
      movePromptDraft(
        { of: 'start', vaultPath, project: start },
        { of: 'thread', vaultPath, threadId },
        thread.title,
      );
    }
  };
  const stop = useAppStore.subscribe(({ activeThreadId }) => {
    if (!activeThreadId || known.has(activeThreadId)) return;
    const thread = threadOf(activeThreadId);
    if (thread && isOwn(thread)) onThread(activeThreadId);
  });
  return { onThread, stop };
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
  /** The notebook whose field this view shows, while it shows one. */
  const shownVaultRef = useRef<string | null>(null);
  const forgetIfEmpty = useCallback(() => {
    if (getNewTaskDraft(vaultPath).text === '') forgetNewTaskDraft(vaultPath);
  }, [vaultPath]);
  useEffect(() => {
    shownVaultRef.current = vaultPath;
    return () => {
      shownVaultRef.current = null;
      forgetIfEmpty();
    };
  }, [vaultPath, forgetIfEmpty]);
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
      // (A field left while it was added, with its view or its notebook, has said goodbye already.)
      if (shownVaultRef.current !== vaultPath) forgetIfEmpty();
    },
    [vaultPath, forgetIfEmpty],
  );
  return { ...(isLocked ? NEW_TASK_LOCKED : draft), vaultPath, setText, setDue, setReminder, added };
}
