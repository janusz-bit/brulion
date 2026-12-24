import { translate } from '@/i18n';
import { normalizeRpcError, type CanvasDocument } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { canvasRefusal } from './canvasErrors';
import { FLUSH_ACTIVE_EDIT_EVENT, type FlushActiveEditDetail } from './draftFlush';
import { boardNameOf } from './draftNames';
import {
  canvasDraftKey,
  deleteCanvasDraft,
  getCanvasDraft,
  listCanvasDrafts,
  putCanvasDraft,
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
  putCanvasDraft({ vaultPath, canvas, base: getCanvasDraft(key)?.base ?? base });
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

/**
 * Saves the board now. Settles when nothing of it is unsaved, also of what is changed meanwhile, or
 * when a save is refused. `isAsked`: the user asked for it, and a refusal is said once more.
 */
export function saveBoard(key: string, { isAsked = false } = {}): Promise<void> {
  const saves = savesOf(key);
  if (isAsked) saves.refusal &&= { ...saves.refusal, code: '' };
  if (saves.saving) {
    saves.isAskedAgain = true;
    return saves.saving;
  }
  if (!getCanvasDraft(key)) {
    forgetBoard(key, saves);
    return Promise.resolve();
  }
  saves.saving = (async () => {
    do {
      saves.isAskedAgain = false;
      if (!(await saveOnce(key, saves))) break;
    } while (saves.isAskedAgain && getCanvasDraft(key));
    saves.saving = null;
    if (!getCanvasDraft(key)) forgetBoard(key, saves);
    else if (saves.timer === null && (saves.refusal || !saves.isHeld)) {
      saveIn(saves.refusal ? saves.pause : CANVAS_AUTOSAVE_MS, key);
    }
  })();
  return saves.saving;
}

/** One save. Whether the file has it. */
async function saveOnce(key: string, saves: BoardSaves): Promise<boolean> {
  const draft = getCanvasDraft(key);
  if (!draft) return false;
  if (saves.timer !== null) clearTimeout(saves.timer);
  saves.timer = null;
  const { canvas: sent, base, vaultPath } = draft;
  const { lockStatus, saveCanvas } = useAppStore.getState();
  if (lockStatus.locked) {
    saves.refusal ??= { code: 'locked', reason: '' };
    return false;
  }
  try {
    await saveCanvas(sent, { base, vaultPath });
  } catch (err) {
    refused(key, saves, err);
    return false;
  }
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
  saves.refusal = { code, reason: canvasRefusal(useAppStore.getState().language, err) };
  if (!isTold) tell(key, saves);
}

/** The message stays until the board is saved. (The question before a quit says it meanwhile.) */
function tell(key: string, { refusal }: BoardSaves): void {
  const draft = getCanvasDraft(key);
  if (!draft || !refusal?.reason || useUnsavedSources.getState().asked) return;
  const { language, pushToast } = useAppStore.getState();
  pushToast({
    id: toastId(key),
    message: translate(language, 'canvasNotSavedToast', {
      name: boardNameOf(draft.canvas.id),
      reason: refusal.reason,
    }),
    tone: 'danger',
    durationMs: 0,
    actionLabel: translate(language, 'commonRetry'),
    onAction: () => void saveBoard(key, { isAsked: true }),
  });
}

/** Saved, or dropped with its notebook. */
function forgetBoard(key: string, saves: BoardSaves): void {
  if (saves.timer !== null) clearTimeout(saves.timer);
  if (saves.refusal) useAppStore.getState().dismissToast(toastId(key));
  boards.delete(key);
}

function toastId(key: string): string {
  return `canvas-not-saved-${key}`;
}

/** Tries what was refused once more: a file changed, or the app was unlocked. */
export function retryRefusedBoards(): void {
  const { vaultPath, lockStatus } = useAppStore.getState();
  if (lockStatus.locked) return;
  for (const { vaultPath: own, canvas } of listCanvasDrafts()) {
    const key = canvasDraftKey(own, canvas.id);
    if (own === vaultPath && boards.get(key)?.refusal) void saveBoard(key);
  }
}

useAppStore.subscribe((now, before) => {
  const isUnlocked = before.lockStatus.locked && !now.lockStatus.locked;
  if (isUnlocked || now.vaultPath !== before.vaultPath) retryRefusedBoards();
});

// On a phone the messages would lie over the question.
useUnsavedSources.subscribe((now, before) => {
  if ((now.asked === null) === (before.asked === null)) return;
  for (const [key, saves] of boards) {
    if (now.asked) useAppStore.getState().dismissToast(toastId(key));
    else tell(key, saves);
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
