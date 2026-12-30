import { create } from 'zustand';
import { normalizeRpcError } from '@/rpc';
import { subscribeQuitCalledOff } from '@/rpc/nativeBridge/windowQuit';
import { settleWithin } from './draftFlush';
import { watchSessionDrafts, type UnsavedDraft } from './sessionDrafts';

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
  /** What is typed now (used to re-arm a quit prompt if the user edits after Discard). */
  text?: () => string;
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

interface QuitDiscard {
  hasText: boolean;
  text: string | undefined;
  code: string | undefined;
  message: string;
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
  /** The drafts the same question is about: a drawing, a comment, a table, a note on a PDF. */
  askedDrafts: UnsavedDraft[];
  /** `true`: leave without them. */
  answer: (leave: boolean) => void;
}

const NOBODY_ASKS = { asked: null, askedDrafts: [], answer: () => {} };
const open = new Set<OpenSource>();
/**
 * Refused sources the user chose "Discard" on during a waiting multi-window quit, kept intact until
 * the app actually exits or the quit is called off (`keepQuitSourcesAgain`).
 */
const quitLetGo = new Map<OpenSource, QuitDiscard>();
let askedAbout: OpenSource[] = [];
/** Brings the open question up to what is not saved now. */
let showQuestion: () => void = () => {};

/** The question `UnsavedSourceQuestion` puts to the user. */
export const useUnsavedSources = create<UnsavedSourcesState>(() => ({
  ...NOBODY_ASKS,
  isDayRefused: false,
}));

function letGoForQuit(source: OpenSource): void {
  const { refusal } = source.saves;
  if (!refusal) return;
  quitLetGo.set(source, {
    hasText: typeof source.editor.text === 'function',
    text: source.editor.text?.(),
    code: refusal.code,
    message: refusal.message,
  });
}

function isLetGoForQuit(source: OpenSource): boolean {
  const kept = quitLetGo.get(source);
  if (!kept) return false;
  const { refusal } = source.saves;
  if (!refusal) {
    quitLetGo.delete(source);
    return false;
  }
  const matchesRefusal = kept.code === refusal.code && kept.message === refusal.message;
  const matchesText = !kept.hasText || kept.text === source.editor.text?.();
  if (matchesRefusal && matchesText) return true;
  quitLetGo.delete(source);
  return false;
}

/**
 * The quit is off: deferred Source texts stay intact and ask again on the next quit, and their
 * dismissed refusal messages come back (unless another question currently displays them).
 */
export function keepQuitSourcesAgain(): void {
  if (quitLetGo.size === 0) return;
  const deferred = [...quitLetGo.keys()];
  quitLetGo.clear();
  for (const source of deferred) {
    if (open.has(source) && source.saves.refusal !== null && !askedAbout.includes(source)) {
      source.saves.tellAgain();
    }
  }
}

subscribeQuitCalledOff(keepQuitSourcesAgain);

/** The refusals changed: what the app shows of them follows. */
function showRefusals(): void {
  const isDayRefused = [...open].some(
    ({ editor, saves }) => editor.place === 'day' && saves.refusal !== null,
  );
  if (useUnsavedSources.getState().isDayRefused !== isDayRefused) {
    useUnsavedSources.setState({ isDayRefused });
  }
  showQuestion();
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
    quitLetGo.delete(source);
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
      const kept = quitLetGo.get(source);
      if (kept && (kept.code !== code || kept.message !== message)) {
        quitLetGo.delete(source);
      }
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
 * asked about what is still not saved. "Discard" lets go of it and answers `true` — except with
 * `staysWhenSaved` (a multi-window quit), where the text stays intact until the quit either ends
 * the app or is called off (`keepQuitSourcesAgain`), while own-window close and navigation still
 * ask and discard immediately. A try that saves it while the question is open answers `true` too,
 * or `false` with `staysWhenSaved` and where the question was about drafts as well.
 *
 * `drafts`: the work in no file yet that is lost too. The one question is about all of it, and
 * letting go of the drafts is the caller's.
 */
export function leaveSources(
  leaves: (editor: SourceEditor) => boolean = () => true,
  {
    isTried = false,
    staysWhenSaved = false,
    drafts = () => [],
  }: { isTried?: boolean; staysWhenSaved?: boolean; drafts?: () => UnsavedDraft[] } = {},
): true | Promise<boolean> {
  const unsaved = () =>
    [...open].filter(
      (source) =>
        source.saves.refusal !== null &&
        leaves(source.editor) &&
        !(staysWhenSaved && isLetGoForQuit(source)),
    );
  if (unsaved().length === 0 && drafts().length === 0) return true;
  return (async () => {
    if (!isTried) {
      const tries = unsaved().filter(({ editor }) => !editor.isLocked());
      await settleWithin(
        tries.map(({ editor }) => editor.save()),
        LAST_TRY_MS,
      );
    }
    const sources = unsaved();
    if (sources.length === 0 && drafts().length === 0) return true;
    return ask({ sources, drafts, whenSaved: !staysWhenSaved });
  })();
}

/** Whether a text on the screen was refused and is not saved yet. */
export function someSourceIsRefused(): boolean {
  return [...open].some(({ saves }) => saves.refusal !== null);
}

interface Question {
  sources?: OpenSource[];
  /** Texts no Source editor holds. */
  texts?: UnsavedSource[];
  drafts: () => UnsavedDraft[];
  /**
   * The answer once no text of it is unsaved any more. (`false` where drafts were asked about: one
   * that is gone was saved, or a lock took it, and only the user's own answer says that it may.)
   */
  whenSaved: boolean;
}

function ask({ sources = [], texts = [], drafts, whenSaved }: Question): Promise<boolean> {
  // One question at a time: who asked before stays.
  useUnsavedSources.getState().answer(false);
  // The question says it meanwhile, where on a phone the message would lie over it.
  sources.forEach(({ editor }) => editor.tell(null));
  let isAboutDrafts = false;
  return new Promise((resolve) => {
    askedAbout = sources;
    showQuestion = () => {
      // A text is refused for another reason by now, a drawing was saved, a note was locked.
      const asked = [...texts, ...sources.flatMap(describe)];
      const askedDrafts = drafts();
      isAboutDrafts ||= askedDrafts.length > 0;
      if (asked.length + askedDrafts.length > 0) useUnsavedSources.setState({ asked, askedDrafts });
      else useUnsavedSources.getState().answer(whenSaved && !isAboutDrafts);
    };
    const stopWatching = watchSessionDrafts(() => showQuestion());
    useUnsavedSources.setState({
      answer: (leave) => {
        stopWatching();
        askedAbout = [];
        showQuestion = () => {};
        useUnsavedSources.setState(NOBODY_ASKS);
        const unsaved = sources.filter(({ saves }) => saves.refusal !== null);
        if (leave) {
          if (whenSaved) unsaved.forEach(letGo);
          else unsaved.forEach(letGoForQuit);
        } else {
          unsaved.forEach(({ saves }) => saves.tellAgain());
        }
        resolve(leave);
      },
    });
    showQuestion();
  });
}

/** The same question in a window that has texts no Source editor holds: `true`, leave without them. */
export function askAboutTexts(
  texts: UnsavedSource[],
  drafts: () => UnsavedDraft[],
  { staysWhenSaved = false } = {},
): Promise<boolean> {
  return ask({ texts, drafts, whenSaved: !staysWhenSaved });
}

function letGo(source: OpenSource): void {
  quitLetGo.delete(source);
  source.editor.drop();
  source.saves.saved();
}

/** The note was deleted: what was typed into it goes with it. */
export function dropSources(pageId: string): void {
  for (const source of open) {
    if (source.editor.note().id === pageId) letGo(source);
  }
}
