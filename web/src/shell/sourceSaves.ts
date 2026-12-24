import { create } from 'zustand';
import { normalizeRpcError } from '@/rpc';
import { settleWithin } from './draftFlush';

/**
 * The Source editors on the screen (of a page, of a journal day) whose text could not be saved.
 *
 * A Source editor saves by itself, so a refused save (the file is gone or cannot be written, the
 * disk is full, the note was locked meanwhile) leaves a text that is on the screen only. It is told
 * once, it is tried again at growing intervals however much is typed meanwhile, and whoever is about
 * to take the editor away asks first (`leaveSources`).
 */

/** Where the editor stands: the page of the main view or of a window, the split pane, the journal. */
export type SourcePlace = 'page' | 'split' | 'day';

export interface Refusal {
  code: string | undefined;
  message: string;
}

export interface SourceEditor {
  place: SourcePlace;
  /** The note as it is called now. */
  note: () => { id: string; title: string };
  /** Saves what is typed, if it is not saved. The answer goes to `saved` or `refused`. */
  save: () => Promise<unknown>;
  /** No save is tried by itself behind a lock: the unlock has the text saved. */
  isLocked: () => boolean;
  /** Lets go of the text: the user chose to leave without it. */
  drop: () => void;
  /** Says that the text is not saved; `null` takes it back. */
  tell: (refusal: Refusal | null) => void;
}

export interface SourceSaves {
  readonly refusal: Refusal | null;
  /**
   * The tries go by the clock, however much is typed. (Not those of a locked note or app: what is
   * typed in it, or was before, is saved as soon as it is unlocked.)
   */
  readonly isByClock: boolean;
  saved: () => void;
  refused: (err: unknown) => void;
  /** Says it once more: the user asked for the save, and may have closed the message. */
  tellAgain: () => void;
  /** The editor is gone. What it could not save is handed over by the editor itself. */
  close: () => void;
}

/** The pause before the first try after a refusal; it doubles with each, up to the longest. */
export const SOURCE_RETRY_FIRST_MS = 5_000;
export const SOURCE_RETRY_LONGEST_MS = 60_000;
/** How long the last try before the question is waited for. */
const LAST_TRY_MS = 2_000;

interface OpenSource {
  editor: SourceEditor;
  saves: SourceSaves;
}

export interface UnsavedSource {
  id: string;
  title: string;
  refusal: Refusal;
}

interface UnsavedSourcesState {
  /** Whether a day of the journal has a text that was refused. */
  isDayRefused: boolean;
  /** The texts the user is asked about, `null` while nobody asks. */
  asked: UnsavedSource[] | null;
  /** `true`: leave without them. */
  answer: (leave: boolean) => void;
}

const NOBODY_ASKS = { asked: null, answer: () => {} };
const open = new Set<OpenSource>();
let askedAbout: OpenSource[] = [];
let answerWhenSaved = true;

/** The question `UnsavedSourceQuestion` puts to the user. */
export const useUnsavedSources = create<UnsavedSourcesState>(() => ({
  ...NOBODY_ASKS,
  isDayRefused: false,
}));

/** The refusals changed: what the app shows of them follows. */
function showRefusals(): void {
  const isDayRefused = [...open].some(
    ({ editor, saves }) => editor.place === 'day' && saves.refusal !== null,
  );
  if (useUnsavedSources.getState().isDayRefused !== isDayRefused) {
    useUnsavedSources.setState({ isDayRefused });
  }
  if (askedAbout.length === 0) return;
  // Nothing is left to ask about, or it is refused for another reason by now.
  const asked = askedAbout.flatMap(describe);
  if (asked.length === 0) useUnsavedSources.getState().answer(answerWhenSaved);
  else useUnsavedSources.setState({ asked });
}

function describe({ editor, saves }: OpenSource): UnsavedSource[] {
  return saves.refusal ? [{ ...editor.note(), refusal: saves.refusal }] : [];
}

export function openSourceSaves(editor: SourceEditor): SourceSaves {
  let refusal: Refusal | null = null;
  let timer: ReturnType<typeof setTimeout> | null = null;
  let pause = SOURCE_RETRY_FIRST_MS;

  const tryLater = () => {
    timer = setTimeout(async () => {
      timer = null;
      if (!editor.isLocked()) {
        pause = Math.min(pause * 2, SOURCE_RETRY_LONGEST_MS);
        await editor.save();
      }
      // Whatever became of this try: a text that is not saved always has a next one.
      if (refusal !== null && timer === null) tryLater();
    }, pause);
  };
  const forget = () => {
    if (timer !== null) clearTimeout(timer);
    timer = null;
    pause = SOURCE_RETRY_FIRST_MS;
    if (refusal === null) return false;
    refusal = null;
    editor.tell(null);
    showRefusals();
    return true;
  };

  const saves: SourceSaves = {
    get refusal() {
      return refusal;
    },
    get isByClock() {
      return refusal !== null && refusal.code !== 'note_locked' && refusal.code !== 'locked';
    },
    saved: () => {
      // What was typed while that save was on its way is not in it, and waited for its answer.
      if (forget()) void editor.save();
    },
    refused: (err) => {
      if (!open.has(source)) return;
      const { code, message } = normalizeRpcError(err);
      const before = refusal;
      if (timer === null) tryLater();
      // Behind the app's lock nothing is told, and why the text was refused before stays: the
      // unlock sends it again.
      if (code === 'locked' && before) return;
      refusal = { code, message };
      showRefusals();
      // Once for each reason (the note is unlocked, and now the disk is full), and not while the
      // question says it.
      const isTold = before !== null && before.code === code;
      if (code !== 'locked' && !isTold && !askedAbout.includes(source)) {
        editor.tell(refusal);
      }
    },
    tellAgain: () => {
      if (refusal && refusal.code !== 'locked') editor.tell(refusal);
    },
    close: () => {
      open.delete(source);
      forget();
    },
  };
  const source: OpenSource = { editor, saves };
  open.add(source);
  return saves;
}

/**
 * Whether the editors `leaves` names may go. `true` at once when none of them has a text that was
 * refused; else each is tried once more (not with `isTried`: the caller just did), and the user is
 * asked about what is still not saved. "Discard" lets go of it and answers `true`. A try that saves
 * it while the question is open answers `true` too, or `false` with `staysWhenSaved`.
 */
export function leaveSources(
  leaves: (editor: SourceEditor) => boolean = () => true,
  { isTried = false, staysWhenSaved = false } = {},
): true | Promise<boolean> {
  const unsaved = () =>
    [...open].filter(({ editor, saves }) => saves.refusal !== null && leaves(editor));
  if (unsaved().length === 0) return true;
  return (async () => {
    if (!isTried) {
      const tries = unsaved().filter(({ editor }) => !editor.isLocked());
      await settleWithin(
        tries.map(({ editor }) => editor.save()),
        LAST_TRY_MS,
      );
    }
    const sources = unsaved();
    return sources.length === 0 || ask(sources, !staysWhenSaved);
  })();
}

/** Whether a text on the screen was refused and is not saved yet. */
export function someSourceIsRefused(): boolean {
  return [...open].some(({ saves }) => saves.refusal !== null);
}

function ask(sources: OpenSource[], whenSaved: boolean): Promise<boolean> {
  // One question at a time: who asked before stays.
  useUnsavedSources.getState().answer(false);
  // The question says it meanwhile, where on a phone the message would lie over it.
  sources.forEach(({ editor }) => editor.tell(null));
  return new Promise((resolve) => {
    askedAbout = sources;
    answerWhenSaved = whenSaved;
    useUnsavedSources.setState({
      asked: sources.flatMap(describe),
      answer: (leave) => {
        askedAbout = [];
        useUnsavedSources.setState(NOBODY_ASKS);
        const unsaved = sources.filter(({ saves }) => saves.refusal !== null);
        if (leave) unsaved.forEach(letGo);
        else unsaved.forEach(({ saves }) => saves.tellAgain());
        resolve(leave);
      },
    });
  });
}

/** The same question about a text no Source editor holds: `true`, leave without it. */
export function askAboutText(text: UnsavedSource): Promise<boolean> {
  useUnsavedSources.getState().answer(false);
  return new Promise((resolve) => {
    useUnsavedSources.setState({
      asked: [text],
      answer: (leave) => {
        useUnsavedSources.setState(NOBODY_ASKS);
        resolve(leave);
      },
    });
  });
}

function letGo({ editor, saves }: OpenSource): void {
  editor.drop();
  saves.saved();
}

/** The note was deleted: what was typed into it goes with it. */
export function dropSources(pageId: string): void {
  for (const source of open) {
    if (source.editor.note().id === pageId) letGo(source);
  }
}
