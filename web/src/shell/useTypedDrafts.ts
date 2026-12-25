// The fields whose text outlives their view: a message to an agent and a new task. What they hold is
// in `sessionDrafts`; behind the app's lock they show nothing of it.
import { useCallback, useEffect, useRef, useSyncExternalStore } from 'react';
import { openConversation, useAppStore, type AppState } from '@/store/appStore';
import type { ComposerPicture } from '@/views/remotePictures';
import {
  endOutgoingLine,
  forgetNewTaskDraft,
  getNewTaskDraft,
  getOutgoingLine,
  getPromptDraft,
  isPromptOnItsWay,
  moveOutgoingLine,
  movePromptDraft,
  passOutgoing,
  promptKey,
  queueOutgoing,
  startOutgoingLine,
  takeOutgoing,
  updateNewTaskDraft,
  updatePromptDraft,
  watchFieldDrafts,
  withdrawOutgoing,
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
 * For a thread that is about to be made for `project` from the start field of `from` (empty: that of
 * all projects). What stands in that field, and in the project's own, goes into the thread once its
 * id is known: the function this answers takes it there.
 */
export function takeStartFieldAlong(vaultPath: string, project: string, from: string) {
  const starts = from === '' ? [project, ''] : [project];
  return takeAlong(
    vaultPath,
    starts.map((start) => ({ of: 'start', vaultPath, project: start })),
  );
}

function takeAlong(vaultPath: string, places: PromptPlace[]) {
  return (threadId: string) => {
    const { vaultPath: open, agentThreads } = useAppStore.getState();
    const thread = agentThreads.find((th) => th.id === threadId);
    if (open !== vaultPath || !thread) return;
    for (const place of places) {
      movePromptDraft(place, { of: 'thread', vaultPath, threadId }, thread.title);
    }
  };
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

/** A message written in the composer at `place`, in Agents or in the chat beside the page. */
export interface PromptToSend {
  place: Extract<PromptPlace, { of: 'thread' | 'start' | 'paneChat' }>;
  text: string;
  /** What its thread is called ('' for one that is only made with it). */
  name: string;
  /** What a thread made with it is filed under. */
  project: string;
  /** With what the store wants to know of the send. `isBehind`: others of the conversation went first. */
  deliver: (
    sent: Pick<Parameters<AppState['sendAgentMessage']>[0], 'onThread' | 'openedAtSend'>,
    isBehind: boolean,
  ) => Promise<void>;
}

/**
 * Sends the message, and answers when it and those written after it are delivered. The messages of
 * one conversation go one after another, as they were written: one sent while the agent still starts
 * for the one before it would be refused. What did not go comes back into its composer.
 */
export async function sendPrompt(message: PromptToSend): Promise<void> {
  const { place, text, name, project } = message;
  const { vaultPath: notebook } = place;
  const ahead = getOutgoingLine(place);
  // (Its thread is only being made: the text waits in the composer.)
  if (ahead && place.of !== 'thread') return;
  updatePromptDraft(place, () => ({ text: '' }));
  const openedAtSend = openConversation();
  if (ahead) {
    queueOutgoing(ahead, { text, deliver: (onThread) => message.deliver({ onThread, openedAtSend }, true) });
    return;
  }
  const line = startOutgoingLine(place, name, {
    text,
    deliver: (onThread) => message.deliver({ onThread, openedAtSend }, false),
  });
  let takeRestAlong =
    place.of === 'start'
      ? takeStartFieldAlong(notebook, project, place.project)
      : place.of === 'paneChat'
        ? takeAlong(notebook, [place])
        : null;
  // A quit waits until the agent has the message, and asks about it if that takes longer.
  const settle = holdQuitFor();
  let madeThreadId: string | null = null;
  const onThread = (id: string, isTaken: boolean) => {
    takeRestAlong?.(id);
    // (Only what stood there when its thread was made: the field is another conversation's now.)
    takeRestAlong = null;
    if (!isTaken) {
      // (On its way to a paired computer, for a minute maybe: the user goes on in the thread.)
      const title = useAppStore.getState().agentThreads.find((th) => th.id === id)?.title ?? '';
      moveOutgoingLine(line, { of: 'thread', vaultPath: notebook, threadId: id }, title);
      return;
    }
    if (place.of !== 'thread') madeThreadId = id;
    takeOutgoing(line);
    if (line.messages.length === 1) settle();
  };
  // Those that did not go come back into the composer, before what was typed since; not into that
  // of a thread deleted meanwhile.
  const putBack = async () => {
    // (In the line until the threads are read, for a quit to ask about them. What is sent meanwhile
    // stands behind them and goes on, unless its notebook is not open any more.)
    const failed = line.messages.length;
    const isGone =
      line.place.of === 'thread' && (await isThreadGone(notebook, line.place.threadId));
    const isLeft = useAppStore.getState().vaultPath !== notebook;
    const back = withdrawOutgoing(line, isLeft ? line.messages.length : failed);
    if (isGone || line.isDropped) return;
    if (madeThreadId !== null) {
      // (Its thread was shown and never saved: what was typed on there has no field any more.)
      const made: PromptPlace = { of: 'thread', vaultPath: notebook, threadId: madeThreadId };
      movePromptDraft(made, line.place, '');
    }
    updatePromptDraft(line.place, (now) => ({
      text: [...back.map((one) => one.text), now.text].filter((one) => one.trim()).join('\n\n'),
      // (The thread may have been renamed since the message was written.)
      name: line.name,
    }));
  };
  try {
    // (Nothing more goes to a thread that was deleted: it would be made anew.)
    for (let next = line.messages[0]; next && !line.isDropped; next = line.messages[0]) {
      try {
        await next.deliver(onThread);
        passOutgoing(line);
        const { activeAiStream: answering, vaultPath } = useAppStore.getState();
        // (The built-in AI has no line: it takes the next message once it is done.)
        const builtInAiAnswers =
          line.place.of === 'thread' &&
          answering?.threadId === line.place.threadId &&
          !answering.acpSessionId;
        if (line.messages.length > 0 && (builtInAiAnswers || vaultPath !== notebook)) {
          await putBack();
        }
      } catch (err) {
        await putBack();
        useAppStore.getState().pushToast({
          id: `agents-send-err-${Date.now()}`,
          message: err instanceof Error ? err.message : String(err),
          tone: 'danger',
        });
      }
    }
  } finally {
    endOutgoingLine(line);
    settle();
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
