import { translate } from '@/i18n';
import { normalizeRpcError, type CanvasDocument } from '@/rpc';
import { useAppStore, type AppState } from '@/store/appStore';
import { canvasRefusal } from './canvasErrors';
import { FLUSH_ACTIVE_EDIT_EVENT, type FlushActiveEditDetail } from './draftFlush';
import { boardNameOf } from './draftNames';
import {
  canvasDraftKey,
  deleteCanvasDraft,
  getCanvasDraft,
  listCanvasDrafts,
  putCanvasDraft,
  watchSessionDrafts,
} from './sessionDrafts';
import { SOURCE_RETRY_FIRST_MS, SOURCE_RETRY_LONGEST_MS, useUnsavedSources } from './sourceSaves';

/**
 * A board (`CanvasView`) saves itself. Every change makes its draft (`sessionDrafts.ts`): the board
 * as the user has it and the one it was made from. The draft goes into the file a moment later, at
 * once when the view, the board or the app is left, and is gone when the file has all of it.
 *
 * The shell merges it card by card with what the file has got meanwhile from elsewhere, and answers
 * both (`canvas.save` with `base`). A board changed again before that answer is made from the one
 * that was sent: it is saved so, and shown merged once nothing of it is unsaved.
 *
 * A save that is refused leaves the draft where it is, is told once for each reason and tried again
 * by the clock, as the text of a Source editor is (`sourceSaves.ts`).
 */

export const CANVAS_AUTOSAVE_MS = 450;

interface BoardSaves {
  timer: ReturnType<typeof setTimeout> | null;
  /** The save on its way, and the one after it when somebody asked for that. */
  saving: Promise<void> | null;
  isAskedAgain: boolean;
  /** A card is held or stretched: the board is saved when it is let go of. */
  isHeld: boolean;
  /** Why the last save was refused. */
  refusal: { code: string | undefined; reason: string } | null;
  pause: number;
}

const boards = new Map<string, BoardSaves>();

function savesOf(key: string): BoardSaves {
  let saves = boards.get(key);
  if (!saves) {
    saves = {
      timer: null,
      saving: null,
      isAskedAgain: false,
      isHeld: false,
      refusal: null,
      pause: SOURCE_RETRY_FIRST_MS,
    };
    boards.set(key, saves);
  }
  return saves;
}

function saveIn(ms: number, key: string): void {
  const saves = savesOf(key);
  if (saves.timer !== null) clearTimeout(saves.timer);
  saves.timer = setTimeout(() => {
    saves.timer = null;
    void saveBoard(key);
  }, ms);
}

/**
 * The user changed the board: `canvas` is it now, `base` the one before the change (it counts when
 * nothing was unsaved). `isHeld`: the change goes on, and the save waits for the end of it.
 */
export function boardChanged(
  vaultPath: string,
  canvas: CanvasDocument,
  base: CanvasDocument,
  { isHeld = false }: { isHeld?: boolean } = {},
): void {
  const key = canvasDraftKey(vaultPath, canvas.id);
  const draft = getCanvasDraft(key);
  // (What is left of a draft that was dropped is not about this one.)
  if (!draft) forgetBoard(key);
  putCanvasDraft({ vaultPath, canvas, base: draft?.base ?? base });
  const saves = savesOf(key);
  saves.isHeld = isHeld;
  // (After a refusal the tries go by the clock, however much is changed.)
  if (saves.refusal) return;
  if (!isHeld) saveIn(CANVAS_AUTOSAVE_MS, key);
  else if (saves.timer !== null) {
    clearTimeout(saves.timer);
    saves.timer = null;
  }
}

/** Whether the shell would take a save of a board of this notebook now. */
function isReachable(vaultPath: string): boolean {
  const { lockStatus, vaultPath: notebook } = useAppStore.getState();
  return !lockStatus.locked && notebook === vaultPath;
}

/**
 * Saves the board now. Settles when nothing of it is unsaved, also of what is changed meanwhile, or
 * when a save is refused. `isAsked`: the user asked for it, and a refusal is said once more.
 */
export function saveBoard(key: string, { isAsked = false } = {}): Promise<void> {
  if (!getCanvasDraft(key)) {
    forgetBoard(key);
    return Promise.resolve();
  }
  const saves = savesOf(key);
  if (isAsked) saves.refusal &&= { ...saves.refusal, code: '' };
  if (saves.saving) {
    saves.isAskedAgain = true;
    return saves.saving;
  }
  // (Said before the first save is sent: its event may come before the call for it is back.)
  let isOver = () => {};
  const saving = new Promise<void>((resolve) => {
    isOver = resolve;
  });
  saves.saving = saving;
  void saveAll(key, saves, isAsked).finally(isOver);
  return saving;
}

async function saveAll(key: string, saves: BoardSaves, isAsked: boolean): Promise<void> {
  do {
    saves.isAskedAgain = false;
    if (!(await saveOnce(key, saves, isAsked))) break;
  } while (saves.isAskedAgain && getCanvasDraft(key));
  saves.saving = null;
  if (boards.get(key) !== saves) return;
  const draft = getCanvasDraft(key);
  if (!draft) {
    forgetBoard(key);
    return;
  }
  // (Behind the lock, or with another notebook open, nothing is tried: `boardsFollowStore`.)
  if (saves.timer !== null || !isReachable(draft.vaultPath)) return;
  if (saves.refusal) saveIn(saves.pause, key);
  else if (!saves.isHeld) saveIn(CANVAS_AUTOSAVE_MS, key);
}

/** One save. Whether the file has it. */
async function saveOnce(key: string, saves: BoardSaves, isAsked: boolean): Promise<boolean> {
  const draft = getCanvasDraft(key);
  if (!draft) return false;
  if (saves.timer !== null) clearTimeout(saves.timer);
  saves.timer = null;
  const { canvas: sent, base, vaultPath } = draft;
  const { language, lockStatus, saveCanvas } = useAppStore.getState();
  if (!isReachable(vaultPath)) {
    // Why it was refused before stays. It is tried once it can be.
    saves.refusal ??= { code: '', reason: '' };
    if (isAsked && !lockStatus.locked) tell(key, translate(language, 'canvasReasonNotebook'));
    return false;
  }
  // (Dropped meanwhile, with its notebook: a draft that is there now is another one.)
  const isDropped = () => boards.get(key) !== saves;
  try {
    await saveCanvas(sent, { base, vaultPath });
  } catch (err) {
    if (!isDropped()) refused(key, saves, err);
    return false;
  }
  if (isDropped()) return false;
  if (saves.refusal) useAppStore.getState().dismissToast(toastId(key));
  saves.refusal = null;
  saves.pause = SOURCE_RETRY_FIRST_MS;
  const now = getCanvasDraft(key);
  if (now?.canvas === sent) deleteCanvasDraft(key);
  else if (now) putCanvasDraft({ ...now, base: sent });
  return true;
}

function refused(key: string, saves: BoardSaves, err: unknown): void {
  const { code } = normalizeRpcError(err);
  if (saves.refusal) saves.pause = Math.min(saves.pause * 2, SOURCE_RETRY_LONGEST_MS);
  const isTold = saves.refusal !== null && saves.refusal.code === code;
  // Behind the app's lock nothing is told, and why it was refused before stays: the unlock saves it.
  if (code === 'locked') {
    saves.refusal ??= { code, reason: '' };
    return;
  }
  const reason = canvasRefusal(useAppStore.getState().language, err);
  saves.refusal = { code, reason };
  if (!isTold) tell(key, reason);
}

/** The message stays until the board is saved. (The question before a quit says it meanwhile.) */
function tell(key: string, reason: string): void {
  const draft = getCanvasDraft(key);
  if (!draft || !reason || useUnsavedSources.getState().asked) return;
  const { language, pushToast } = useAppStore.getState();
  pushToast({
    id: toastId(key),
    message: translate(language, 'canvasNotSavedToast', {
      name: boardNameOf(draft.canvas.id),
      reason,
    }),
    tone: 'danger',
    durationMs: 0,
    actionLabel: translate(language, 'commonRetry'),
    onAction: () => void saveBoard(key, { isAsked: true }),
  });
}

/** Its draft is gone: saved, or dropped with its notebook. */
function forgetBoard(key: string): void {
  const saves = boards.get(key);
  if (!saves) return;
  if (saves.timer !== null) clearTimeout(saves.timer);
  if (saves.refusal) useAppStore.getState().dismissToast(toastId(key));
  boards.delete(key);
}

function toastId(key: string): string {
  return `canvas-not-saved-${key}`;
}

/** Tries the boards of the open notebook that were refused once more: a file changed. */
export function retryRefusedBoards(): void {
  for (const { vaultPath, canvas } of listCanvasDrafts()) {
    const key = canvasDraftKey(vaultPath, canvas.id);
    if (isReachable(vaultPath) && boards.get(key)?.refusal) void saveBoard(key);
  }
}

/** The app was unlocked, or another notebook is open: its boards are tried at once. */
export function boardsFollowStore(now: AppState, before: AppState): void {
  const isUnlocked = before.lockStatus.locked && !now.lockStatus.locked;
  if (isUnlocked || now.vaultPath !== before.vaultPath) retryRefusedBoards();
}

// (`appStore.ts` imports this module: nothing here may use the store before it is there.)
watchSessionDrafts(() => {
  for (const key of boards.keys()) if (!getCanvasDraft(key)) forgetBoard(key);
});

// On a phone the messages would lie over the question.
useUnsavedSources.subscribe((now, before) => {
  if ((now.asked === null) === (before.asked === null)) return;
  for (const [key, saves] of boards) {
    if (now.asked) useAppStore.getState().dismissToast(toastId(key));
    else tell(key, saves.refusal?.reason ?? '');
  }
});

if (typeof window !== 'undefined') {
  // (`flushActiveEdits`: the app quits or locks, another notebook is opened, Home on a phone.)
  window.addEventListener(FLUSH_ACTIVE_EDIT_EVENT, (event) => {
    const { vaultPath } = useAppStore.getState();
    const { detail } = event as CustomEvent<FlushActiveEditDetail | null>;
    for (const { vaultPath: own, canvas } of listCanvasDrafts()) {
      if (own === vaultPath) detail?.promises.push(saveBoard(canvasDraftKey(own, canvas.id)));
    }
  });
}
