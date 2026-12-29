/**
 * The keys pressed while the outliner waits for the shell.
 *
 * Enter, Backspace at the start of a block, Tab, an undo… are steps: the shell carries them out, and
 * in a long note its answer takes longer than the next letters. Each key does what it would have
 * done had the person waited for the step before it:
 *
 * * After a step that leaves the caret in its text (`TYPED_ON`: Tab, a join, a task's box) typing
 *   goes on in the field, at once on the screen. A join takes that text along to the block that holds
 *   it from then on, with the caret where it was in it.
 * * After any other step (Enter, an undo), and after a second step pressed during the first, it is not
 *   known yet where the text will be: the keys wait, in their order, and are pressed again in the
 *   field the caret is in then.
 * * When the person leaves the block meanwhile (another block, another view, the lock), what was
 *   typed for it is still carried out and saved, without taking the keyboard back: each key does
 *   what it would have done there (`endAway`), in the "add a block" row too. In that very block,
 *   edited again meanwhile, the keys wait for their end (`back`).
 * * A step that is refused changes nothing: the keys after it go into the block as it is.
 *
 * A step is one job in the page's line (`PageLine`), with all that is done for the keys behind it.
 * And while it is on its way the text of its block is the step's (`ownsText`): a save asked for
 * meanwhile is made once the step has landed, of what the field holds then. So a text is never on
 * its way twice, once as it was typed and once as the note reads it.
 *
 * `BlockOutliner` gives the steps themselves (`StepHost.perform`); `BlockItem` asks where a key goes.
 */
import { flushSync } from 'react-dom';
import { isRetired } from './androidRetire';
import { textOnItsWay } from './draftFlush';
import type { PageLine } from './pageLine';
import {
  applyTextOp,
  asNoteReads,
  classifySplitKey,
  extractSplitChangeOps,
  isApart,
  mergedOver,
  placeInReading,
  type SplitKeyLike,
  type TextOp,
  type TextSpot,
} from './splitKeystrokeBuffer';

/** `data-block-input` of the add-a-block row's editor. */
export const APPEND_BLOCK_INPUT = '__append__';

export type StepKind =
  | 'split'
  | 'join'
  | 'indent'
  | 'outdent'
  | 'moveUp'
  | 'moveDown'
  | 'toggleTask'
  | 'toggleFold'
  | 'undo'
  | 'redo'
  | 'up'
  | 'down'
  /** Nothing of its own: a key in the "add a block" row that means the block still on its way. */
  | 'wait'
  /**
   * Nothing of its own either: the block was left with steps on their way and is edited again. Where
   * its text is after them is not known yet, so the keys wait for their end.
   */
  | 'back';

const isKeyless = (kind: StepKind) => kind === 'wait' || kind === 'back';

/** The key that asks for a step: one that has to wait is pressed again. */
const KEY_OF: Partial<Record<StepKind, KeyboardEventInit>> = {
  split: { key: 'Enter' },
  join: { key: 'Backspace' },
  indent: { key: 'Tab' },
  outdent: { key: 'Tab', shiftKey: true },
  moveUp: { key: 'ArrowUp', altKey: true },
  moveDown: { key: 'ArrowDown', altKey: true },
  toggleTask: { key: 'Enter', ctrlKey: true },
  toggleFold: { key: '.', ctrlKey: true },
  undo: { key: 'z', ctrlKey: true },
  redo: { key: 'y', ctrlKey: true },
  up: { key: 'ArrowUp' },
  down: { key: 'ArrowDown' },
};

/** What the key does in the field when it asks for no step there: a Backspace after the join. */
const OP_OF: Partial<Record<StepKind, { op: TextOp }>> = { join: { op: { type: 'backspace' } } };

/** The steps after which the caret is in the text it was in: typing goes on in the field meanwhile. */
const TYPED_ON: ReadonlySet<StepKind> = new Set<StepKind>([
  'join',
  'indent',
  'outdent',
  'moveUp',
  'moveDown',
  'toggleTask',
  'toggleFold',
]);

/** Those of them that change the text themselves or take it to another block. */
const TAKES_TEXT: ReadonlySet<StepKind> = new Set<StepKind>(['join', 'toggleTask']);

/** The caret in a block's text. */
export interface Spot extends TextSpot {
  blockId: string;
  /** What the note has as the block's text, which `text` was made from. */
  base: string;
}

/**
 * Where the caret is after a step: in its field as it is (`stays`), in another text, in the "add a
 * block" row, or nowhere, because the note locked meanwhile (`gone`).
 */
export type AfterStep = 'stays' | 'row' | 'gone' | NextSpot;

export interface NextSpot extends Spot {
  /** The field the step began in goes with this answer, a composition in it too. */
  fieldGoes?: boolean;
}

/** The "add a block" row. */
export interface RowText extends TextSpot {
  indent: number;
  isTask: boolean;
  /** The block it was saved as while it stayed open, for `StepHost.addRow`. */
  standsFor?: unknown;
}

/** A key that waits: pressed again as `key`, and `op` is what the field itself does with it. */
interface HeldKey {
  key?: KeyboardEventInit;
  op?: TextOp;
}

/** What a step is carried out with. */
export interface StepContext {
  /** The block, its text and the caret now: with what is typed on meanwhile. */
  now: () => Spot;
  /** Nobody waits for the step in its field any more. */
  isAway: () => boolean;
  /** The block was left before the step came to it, and what was typed is saved without it. */
  isReleased: boolean;
  /** The step began with another text than its field shows (`StepHost.followed`). */
  isFollowing: boolean;
  /** The text the step began with is in the note, whatever becomes of the step: which one it was. */
  saved: string | null;
  /** Nothing more is typed into the field: the step does not keep the caret in it after all. */
  holdTyping: () => void;
  /**
   * The step is done. Called while the shell's answer comes in, before the window shows it: no key
   * may come between the field that goes and the one that takes its text.
   */
  land: (after: AfterStep) => void;
}

export interface StepHost {
  /** Carries the step out; answers whether the text it began with is in the note. */
  perform: (kind: StepKind, step: StepContext) => Promise<boolean>;
  /** Shows the caret there: `from` is the block it comes from. */
  show: (after: Spot | 'row', from: string) => void;
  /** The field of this outliner that has the keyboard. */
  focusedField: () => HTMLTextAreaElement | null;
  pageId: string;
  /** The page is shown for the so-manyeth time: blocks of the one before are none of its. */
  visit: number;
  /** Carries a step out in its turn (`PageLine.ask`). */
  inTurn: <T>(job: () => Promise<T>) => Promise<T>;
  /**
   * The block is left with `spot`, which the steps save. Answers what the text is made from, once
   * the saves asked for so far have ended.
   */
  leftWith: (spot: Spot) => () => string;
  /** Saves `text`, a change of what the block held as `base` when a step took that along. */
  correct: (blockId: string, base: string, text: string) => void;
  /** Whether the note has `text`, as the block's field shows it. */
  isInNote: (blockId: string, text: string) => boolean;
  /** What the text in the block's field is made from, when it is typed. */
  baseOf: (blockId: string) => string | undefined;
  /** The block was left with `text` in its field, which stays open: it is typed on from that. */
  goesOnFrom: (blockId: string, text: string) => void;
  /**
   * `spot` as its block reads now, when nothing was typed over what that read before; in the block
   * it was joined to, when the steps waited for did that.
   */
  followed: (spot: Spot) => Spot;
  /** The keys typed now are commands of Vim's. */
  isVimCommand: () => boolean;
  /** Saves the text of a block nobody edits any more. */
  save: (spot: Spot) => Promise<void>;
  report: (err: unknown) => void;
  /** The row as it is, which the steps have from now on: it is empty for whoever asks next. */
  takeRow: () => RowText;
  /** Where the caret goes below the last block: the row, or that block when it is empty. */
  openRow: () => RowText | NextSpot;
  /** The end of the last block above the row (which may be a block of its own by now). */
  lastSpot: (row: RowText) => Promise<NextSpot | null>;
  /** The row's level after a Tab (`by` 1) or a Shift+Tab. */
  indentRow: (row: RowText, by: number) => number;
  /** Puts the row's text into the note; a failure is told. */
  addRow: (row: RowText) => Promise<void>;
  /** Says that `text` is in no block. */
  sayNotSaved: (err: unknown, text: string) => void;
}

type TextFieldLike = Pick<HTMLTextAreaElement, 'value' | 'selectionStart' | 'selectionEnd'>;

/** What of a `copy` or `cut` event is used. */
interface CopyEventLike {
  type: string;
  currentTarget: TextFieldLike & Pick<HTMLTextAreaElement, 'setSelectionRange'>;
  clipboardData: Pick<DataTransfer, 'setData'>;
  preventDefault: () => void;
}

type CopyKeyLike = Pick<SplitKeyLike, 'key' | 'ctrlKey' | 'metaKey' | 'shiftKey'>;

/** What `BlockItem` asks. */
export interface BlockStepKeys {
  /** The keys wait: the field takes none, and shows the text the step began with. */
  isHolding: (blockId: string) => boolean;
  /** A step is on its way that may take the block away, or change its text. */
  isMoving: (blockId: string) => boolean;
  /** A step is on its way with the block's text: nothing else saves that until it has landed. */
  ownsText: (blockId: string) => boolean;
  /** Whether a key pressed in `field` means what the step on its way makes of the text or its place. */
  waitsFor: (blockId: string, key: SplitKeyLike, field: TextFieldLike) => boolean;
  /** Keeps a key that waits. `false`: it is no key of the editor's (`isCommand`: one of Vim's). */
  holdKey: (blockId: string, event: SplitKeyLike, isCommand?: boolean) => boolean;
  /**
   * Keeps a change of the field's text that came without a key (a paste, an input method). `true`:
   * it is one of the text the field shows still, which shows it so from now on. `put`: what came in
   * the place of a selection.
   */
  holdChange: (blockId: string, from: string, to: string, put?: string) => boolean;
  /** Keeps a text that is typed at the caret. */
  holdText: (blockId: string, text: string) => void;
  /**
   * A copy or a cut in the field: while the keys wait that shows neither the text nor the selection
   * they make, so what they will select is taken; a cut waits as one of them.
   */
  copy: (blockId: string, event: CopyEventLike) => void;
  /** Every key pressed in the field, before anything is done for it: one may be of a copy or a cut. */
  noteCopyKey: (blockId: string, event: CopyKeyLike) => void;
  /** The clipboard has not got yet what was copied or cut last: a paste would bring an older text. */
  isPasteOutdated: (blockId: string) => boolean;
  /** The caret was put elsewhere in the field with a click while the keys wait: it is one of them. */
  placeCaret: (blockId: string) => void;
  setComposing: (blockId: string, composing: boolean) => void;
  /** The field is left. `true`: what was typed into it is saved with the steps on their way. */
  leave: (blockId: string) => boolean;
}

interface StepRun extends StepContext {
  kind: StepKind;
  /** Of the page the step was taken on, whichever is shown by its end. */
  host: StepHost;
  /** The block that has the text: another one than that of the field, once a join took it there. */
  blockId: string;
  fieldOf: string;
  field: HTMLTextAreaElement | null;
  /** The text the step began with, which it saves. */
  sent: string;
  /** The steps and the text left to do once the block was left. */
  ending: Promise<void>;
  /** What the field held when the keys began to wait, or when it was left. */
  frozen: Spot | null;
  keys: HeldKey[];
  /** The caret of the field as the keys that wait know it (`noteCaret`); `null`: as it is next. */
  seen: { start: number; end: number } | null;
  isComposing: boolean;
  /** What the field showed when the composition began. */
  composedIn: string;
  /**
   * The changes of the text in its block that the step does not take along (`takeChange`), each made of
   * the text the field shows.
   */
  corrections: { from: string; to: string }[];
  /** Where the keys carried out so far have led, once the block was left (`endAway`). */
  place: Spot | RowText | null;
  /** What `frozen` is made from, after the block was left (`StepHost.leftWith`). */
  madeFrom: (() => string) | null;
  /** The row the block was left in (`StepHost.takeRow`). */
  row: RowText | null;
  /** The answer that waits for the end of a composition in the field. */
  after: AfterStep | null;
  hasLanded: boolean;
  done: Promise<unknown>;
}

/** An arrow key that may take the caret into the block above or below. */
const isArrowAway = ({ key }: HeldKey) =>
  !key?.altKey && (key?.key === 'ArrowUp' || key?.key === 'ArrowDown');

/** A plain Enter, which splits the block and moves the caret into the new one. */
const isSplitKey = ({ key }: HeldKey) =>
  Boolean(key && key.key === 'Enter' && !key.ctrlKey && !key.metaKey && !key.altKey && !key.shiftKey);

/** The keys that waited leave the caret in the text it was in. */
const staysInText = (held: HeldKey) =>
  !held.key || held.key.key === 'Tab' || (held.op !== undefined && !isArrowAway(held));

/** Nothing was typed while the keys wait: no key, and no word of the text corrected. */
const isUntouched = ({ keys, frozen }: StepRun) => keys.length === 0 && frozen?.text === frozen?.base;

/** The text and the caret after the keys that wait, where that is known without the shell. */
function spotAfter({ kind, frozen, keys }: StepRun): TextSpot | null {
  if (!frozen || (!TYPED_ON.has(kind) && kind !== 'split' && kind !== 'back') || kind === 'join') return null;
  // (Enter takes nothing away: what is selected goes into the new block.)
  const cut = ({ text, start }: TextSpot): TextSpot => ({ text: text.slice(start), start: 0, end: 0 });
  let spot: TextSpot = kind === 'split' ? cut(frozen) : frozen;
  for (const held of keys) {
    const asked = stepOf(held, spot);
    if (asked === 'split') spot = cut(spot);
    else if (asked === null) spot = held.op ? applyTextOp(spot, held.op) : spot;
    else if (asked === 'end' || !TYPED_ON.has(asked) || TAKES_TEXT.has(asked)) return null;
  }
  return spot;
}

const EDITOR_KEYS = new Set(['Enter', 'Tab', 'Escape', 'ArrowUp', 'ArrowDown']);
const EDITOR_SHORTCUTS = new Set(['z', 'y', '.', 'enter']);

const isRow = (place: Spot | RowText): place is RowText => !('blockId' in place);

/**
 * The step a waiting key asks for when it is not pressed again in a field: `null` when it is one for
 * the text, `end` when the typing ends with it.
 */
function stepOf({ key }: HeldKey, { text, start, end }: TextSpot): StepKind | 'end' | null {
  if (!key) return null;
  const isMod = key.ctrlKey || key.metaKey;
  switch (key.key) {
    case 'Enter':
      if (isMod) return 'toggleTask';
      return key.shiftKey ? null : 'split';
    case 'Tab':
      return key.shiftKey ? 'outdent' : 'indent';
    case 'Backspace':
      return start === 0 && end === 0 ? 'join' : null;
    case 'ArrowUp':
      if (key.altKey) return 'moveUp';
      return text.slice(0, start).includes('\n') ? null : 'up';
    case 'ArrowDown':
      if (key.altKey) return 'moveDown';
      return text.slice(end).includes('\n') ? null : 'down';
    case 'Escape':
      return 'end';
  }
  if (!isMod) return null;
  if (key.key === '.') return 'toggleFold';
  if (key.key?.toLowerCase() === 'y') return 'redo';
  if (key.key?.toLowerCase() === 'z') return key.shiftKey ? 'redo' : 'undo';
  return null;
}

/**
 * How long the start of `text` is that may be a list item's or a task's mark, just typed. The note
 * takes it away from the text, so nothing typed before its end has a place there.
 */
function markLength(text: string): number {
  const [mark] =
    /^[ \t]*(?:(?:[-*+]|\d{1,9}[.)])[ \t]+)?(?:(?:\[[^\]]\]|[A-Z]{3,9})(?=[ \t]|$)[ \t]*)?/.exec(text)!;
  return mark.trim() === '' ? 0 : mark.length;
}

/** The key as it waits; none when it is no key of the editor's. */
function heldKey(event: SplitKeyLike, isCommand = false): HeldKey[] {
  const typed = classifySplitKey(event);
  let op = typed && typed.type !== 'split' ? typed : undefined;
  const { key, ctrlKey, metaKey, altKey, shiftKey } = event;
  const isShortcut = (ctrlKey || metaKey) && EDITOR_SHORTCUTS.has(key.toLowerCase());
  if (!typed && !isShortcut && !isCommand && !EDITOR_KEYS.has(key)) return [];
  if (!shiftKey && !altKey && (key === 'ArrowUp' || key === 'ArrowDown')) {
    // (Within a text of several lines.)
    op = { type: 'move', direction: key === 'ArrowUp' ? 'up' : 'down' };
  }
  const modifierAltGraph = event.getModifierState?.('AltGraph') ?? false;
  return [{ key: { key, ctrlKey, metaKey, altKey, shiftKey, modifierAltGraph }, op }];
}

/**
 * How `to` was made of `text` without a key: what was typed or taken away at the caret waits as keys
 * do; `null` when the text was changed somewhere else in it, a word replaced by autocorrect say.
 * `caret`: where the field has it after the change. What was put in right before it was typed there
 * (the field's caret may be elsewhere than that of the keys that wait).
 */
function opsAtCaret({ text, start, end }: TextSpot, to: string, caret: number): TextOp[] | null {
  const from = caret - (to.length - text.length);
  if (from >= 0 && from < caret && `${to.slice(0, from)}${to.slice(caret)}` === text) {
    return [{ type: 'insert', text: to.slice(from, caret) }];
  }
  const [before, after] = [text.slice(0, start), text.slice(end)];
  const isAround = to.startsWith(before) && to.endsWith(after);
  const isTyped = isAround && to.length >= before.length + after.length;
  const isErased =
    to.length < text.length &&
    ((to.endsWith(after) && before.startsWith(to.slice(0, to.length - after.length))) ||
      (to.startsWith(before) && after.endsWith(to.slice(before.length))));
  return isTyped || isErased ? extractSplitChangeOps(text, to) : null;
}

/** The text of the block with all its corrections; `null` for none. */
function correctedText({ corrections }: StepRun): string | null {
  const [first, ...more] = corrections;
  if (!first) return null;
  return more.reduce((text, { from, to }) => {
    const both = mergedOver(from, { text: to, start: 0, end: 0 }, text);
    return both?.text ?? to;
  }, first.to);
}

const typedText = (keys: HeldKey[]) =>
  keys.map(({ op }) => (op?.type === 'insert' ? op.text : '')).join('');

/** Puts `next` into the field as typing does. */
function write(field: HTMLTextAreaElement, next: TextSpot) {
  const isTyped = field.value !== next.text;
  if (isTyped) {
    // Past the setter React puts on the node, so that the field's own `input` handler sees it.
    const setValue = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set;
    setValue?.call(field, next.text);
  }
  field.setSelectionRange(next.start, next.end, next.isBackward ? 'backward' : 'forward');
  if (isTyped) field.dispatchEvent(new InputEvent('input', { bubbles: true }));
}

/** Draws what `change` changes, and what its effects change (the caret), before anything else. */
function atOnce(change: () => void) {
  flushSync(change);
  flushSync(() => {});
}

export class OutlineSteps implements BlockStepKeys {
  private run: StepRun | null = null;
  /** The runs whose block was left: they end by themselves. */
  private readonly left = new Set<StepRun>();
  /** The keys that wait behind the one being pressed again. */
  private waiting: HeldKey[] = [];
  /**
   * The keys of a step that has landed are being pressed again: it is done but for its turn. The first
   * key of a `wait` has waited for all that was on its way, and does not wait again: each round has
   * a key less, whatever is asked for meanwhile.
   */
  private pressing: 'first' | 'later' | null = null;

  private isClipboardOutdated = false;

  constructor(private readonly host: () => StepHost) {}

  /**
   * Takes a step from `spot`. `null`: another one is on its way, the key waits for it. Otherwise the
   * text that is in the note, once that is known (it may be typed on until the step has its turn),
   * `null` for none; a failure is told here. `key`: of a step
   * that only waits (`wait`), the key that does its work after it.
   */
  begin(
    kind: StepKind,
    spot: Spot,
    field: HTMLTextAreaElement | null,
    key?: SplitKeyLike,
  ): Promise<string | null> | null {
    if (this.run?.blockId === spot.blockId) {
      if (!isKeyless(kind)) this.hold(this.run, { key: KEY_OF[kind], ...OP_OF[kind] });
      return null;
    }
    this.leaveAny();
    const run: StepRun = {
      kind,
      host: this.host(),
      blockId: spot.blockId,
      fieldOf: spot.blockId,
      field,
      sent: spot.text,
      frozen: null,
      keys: [...(key ? heldKey(key) : []), ...this.waiting],
      seen: null,
      isComposing: false,
      composedIn: '',
      corrections: [],
      place: null,
      row: null,
      madeFrom: null,
      saved: null,
      isReleased: false,
      isFollowing: false,
      after: null,
      hasLanded: false,
      ending: Promise.resolve(),
      done: Promise.resolve(),
      now: () => {
        if (run.frozen) return run.madeFrom ? { ...run.frozen, base: run.madeFrom() } : run.frozen;
        if (!run.field) return spot;
        const { value: text, selectionStart: start, selectionEnd: end } = run.field;
        return { ...spot, text, start, end, isBackward: run.field.selectionDirection === 'backward' };
      },
      isAway: () => this.run !== run,
      holdTyping: () => {
        if (run.frozen) return;
        const base = kind === 'back' ? undefined : run.host.baseOf(spot.blockId);
        run.frozen = { ...run.now(), base: base ?? spot.base };
        run.seen = { start: run.frozen.start, end: run.frozen.end };
      },
      land: (after) => this.land(run, after),
    };
    this.waiting = [];
    this.run = run;
    const isInMark = spot.start < markLength(spot.text);
    if (!TYPED_ON.has(kind) || run.keys.length > 0 || isInMark) run.holdTyping();
    const saved = run.host.inTurn(() => this.carryOut(run));
    run.done = saved;
    return saved;
  }

  private async carryOut(run: StepRun): Promise<string | null> {
    let isSaved;
    this.lookAgain(run);
    if (run.frozen) {
      // (What was asked for before it may have changed the text it began with.)
      const { text, base, blockId, start, end } = run.frozen;
      const isAtStart = start === 0 && end === 0;
      run.frozen = run.host.followed(text === base ? run.frozen : run.now());
      if (run.frozen.text !== text || run.frozen.blockId !== blockId) {
        if (run.frozen.blockId !== blockId && isAtStart) {
          // (The block is joined to the one above already.)
          if (run.kind === 'join') run.kind = 'back';
          else if (run.keys[0]?.key?.key === 'Backspace') run.keys.shift();
        }
        run.blockId = run.frozen.blockId;
        run.sent = run.frozen.text;
        run.madeFrom = null;
        run.isFollowing = true;
      }
    }
    try {
      isSaved = await run.host.perform(run.kind, run);
      // (Left to who edited the block: `isReleased`.)
      if (run.isReleased && run.saved === null) isSaved = false;
    } catch (err) {
      run.host.report(err);
      isSaved = run.saved !== null;
    }
    this.land(run, 'stays');
    await run.ending;
    return isSaved ? (run.saved ?? run.sent) : null;
  }

  /** The step on its way for the field of `blockId`. */
  private runOf(blockId: string): StepRun | null {
    return this.run?.blockId === blockId || this.run?.fieldOf === blockId ? this.run : null;
  }

  /** Whether a key that means what is on its way in `line` waits for it (`wait`). */
  hasToWait(line: PageLine): boolean {
    if (this.pressing === 'first') return false;
    return this.pressing ? line.hasWaiting : !line.isIdle;
  }

  isHolding(blockId: string): boolean {
    return Boolean(this.runOf(blockId)?.frozen);
  }

  isMoving(blockId: string): boolean {
    const run = this.runOf(blockId);
    return run !== null && (run.frozen !== null || TAKES_TEXT.has(run.kind));
  }

  ownsText(blockId: string): boolean {
    // (No answer comes to a retired page, and what is typed is sent while it can be.)
    return this.isMoving(blockId) || (this.runOf(blockId) !== null && !isRetired());
  }

  waitsFor(blockId: string, event: SplitKeyLike, field: TextFieldLike): boolean {
    const { key, shiftKey, ctrlKey, metaKey, altKey } = event;
    const run = this.runOf(blockId);
    if (!run) return false;
    // The blocks above and below may be others then.
    // (Ctrl+[ is Vim's Escape.)
    if (run.frozen || key === 'Escape' || (ctrlKey && key === '[')) return true;
    if (key === 'ArrowUp' || key === 'ArrowDown') return true;
    const { value, selectionStart: start, selectionEnd: end } = field;
    // (With Shift what is selected already grows.)
    const isAt = (place: number) =>
      shiftKey ? start === place || end === place : start === place && end === place;
    /** The key goes by words, and finds none before `place`. */
    const goesTo = (place: number, to: 'wordLeft' | 'wordRight') => {
      const spot = { text: value, start: to === 'wordLeft' ? start : end, end };
      const isWord = ctrlKey || altKey;
      return isWord && applyTextOp({ ...spot, end: spot.start }, { type: 'caret', to, selects: false }).start === place;
    };
    const mark = markLength(value);
    if (mark > 0 && (key === 'Home' || key === 'ArrowLeft' || key === 'Backspace')) {
      return key === 'Home' || start <= mark;
    }
    if (run.kind === 'join') {
      if ((ctrlKey || metaKey) && key.toLowerCase() === 'a') return true;
      // Out of this text, into the one above.
      if (key === 'Home') return !value.slice(0, start).includes('\n');
      return key === 'ArrowLeft' && (isAt(0) || goesTo(0, 'wordLeft'));
    }
    if (run.kind === 'toggleTask') {
      // Past the end, where a date may come.
      if (key === 'End') return !value.slice(end).includes('\n');
      if (key === 'ArrowRight' && goesTo(value.length, 'wordRight')) return true;
      return (key === 'ArrowRight' || key === 'Delete') && isAt(value.length);
    }
    return false;
  }

  /**
   * In a block that is edited again the caret may be put elsewhere until the first key. (`shown`: what
   * the field held before the change it is asked for.)
   */
  private lookAgain(run: StepRun, shown?: string) {
    if (run.kind !== 'back' || !isUntouched(run) || !run.frozen || this.run !== run) return;
    const field = run.host.focusedField();
    if (field?.getAttribute('data-block-input') !== run.blockId) return;
    const { value, selectionStart: start, selectionEnd: end } = field;
    const text = shown ?? value;
    // (What is shown is as it was left: nothing is typed over it.)
    run.frozen = { ...run.frozen, text, start, end, base: text };
  }

  placeCaret(blockId: string) {
    const run = this.runOf(blockId);
    const field = run?.host.focusedField();
    // (In a block edited again the caret is asked for with the first key, `lookAgain`.)
    if (!run?.frozen || !field || run.isComposing || (run.kind === 'back' && isUntouched(run))) return;
    const isLeaving =
      run.kind === 'split' ||
      run.kind === 'up' ||
      run.kind === 'down' ||
      run.keys.some((held) => isArrowAway(held) || isSplitKey(held));
    // (The row for a new block, where the keys only wait, is no block to come back to.)
    if (isLeaving && run.kind !== 'wait') {
      // (Back into the block the step leaves: that is where the person sees the caret.)
      const { value: text, selectionStart: start, selectionEnd: end } = field;
      this.leaveAny();
      run.host.goesOnFrom(blockId, text);
      void this.begin('back', { blockId, text, start, end, base: text }, null);
      return;
    }
    if (!run.keys.every(staysInText)) return;
    const { selectionStart: start, selectionEnd: end } = field;
    run.seen = { start, end };
    run.keys.push({ op: { type: 'place', of: run.frozen.text, start, end } });
  }

  /**
   * The browser itself moves the caret and selects for some keys (Ctrl+A, Shift+Home, Ctrl+Left),
   * and tells nobody: where that left the caret is one of the keys that wait.
   */
  private noteCaret(run: StepRun) {
    const field = run.host.focusedField();
    if (!run.frozen || !field || field.value !== run.frozen.text || run.isComposing) return;
    if (field.getAttribute('data-block-input') !== run.fieldOf || !TYPED_ON.has(run.kind)) return;
    const { selectionStart: start, selectionEnd: end } = field;
    const { seen } = run;
    run.seen = { start, end };
    if (!seen || (start === seen.start && end === seen.end) || !run.keys.every(staysInText)) return;
    run.keys.push({ op: { type: 'place', of: run.frozen.text, start, end } });
  }

  private hold(run: StepRun, key: HeldKey) {
    run.holdTyping();
    this.lookAgain(run);
    this.noteCaret(run);
    run.keys.push(key);
  }

  holdKey(blockId: string, event: SplitKeyLike, isCommand = false): boolean {
    const run = this.runOf(blockId);
    if (!run) return false;
    const held = heldKey(event, isCommand);
    for (const key of held) this.hold(run, key);
    return held.length > 0;
  }

  holdText(blockId: string, text: string) {
    const run = this.runOf(blockId);
    if (run) this.hold(run, { op: { type: 'insert', text } });
  }

  holdChange(blockId: string, from: string, to: string, put?: string): boolean {
    const run = this.runOf(blockId);
    if (!run || from === to) return false;
    run.holdTyping();
    this.lookAgain(run, from);
    return this.takeChange(run, from, to, put);
  }

  copy(blockId: string, event: CopyEventLike) {
    const field = event.currentTarget;
    const { selectionStart: start, selectionEnd: end } = field;
    const run = this.runOf(blockId);
    if (!run?.frozen) return;
    this.lookAgain(run);
    this.noteCaret(run);
    // (With no key after the step the browser takes itself what the field shows selected.)
    if (start !== end && run.keys.length === 0) {
      this.isClipboardOutdated = false;
      return;
    }
    const spot = spotAfter(run);
    event.preventDefault();
    this.isClipboardOutdated = spot === null;
    // (Nor may what is typed or pasted next take the place of a text that no clipboard has.)
    if (!spot) run.keys.push({ op: { type: 'unselect' } });
    if (!spot || spot.start === spot.end) return;
    event.clipboardData.setData('text/plain', spot.text.slice(spot.start, spot.end));
    if (event.type === 'cut') run.keys.push({ op: { type: 'delete' } });
    if (start === end) return;
    // (Else a paste of the text that the field shows selected would change nothing there.)
    field.setSelectionRange(end, end);
    run.seen = { start: end, end };
  }

  noteCopyKey(blockId: string, { key, ctrlKey, metaKey, shiftKey }: CopyKeyLike) {
    if (!this.isHolding(blockId)) this.isClipboardOutdated = false;
    // (Until its event comes: a browser may send none for a field with nothing selected.)
    else if (((ctrlKey || metaKey) && /^[xc]$/i.test(key)) || (shiftKey && key === 'Delete')) {
      this.isClipboardOutdated = true;
    }
  }

  isPasteOutdated(blockId: string): boolean {
    return this.isClipboardOutdated && this.isHolding(blockId);
  }

  /** `holdChange` of a run whose keys wait. */
  private takeChange(run: StepRun, from: string, to: string, put?: string): boolean {
    // (The field is drawn again without the change, which may put its caret anywhere.)
    run.seen = null;
    const isLeft = run.after || (!TYPED_ON.has(run.kind) && !isKeyless(run.kind));
    if (put !== undefined && (isLeft || run.keys.length > 0)) {
      // (Selected in the text the caret leaves, which the person did not mean: that one stays. Else it
      // comes behind the keys that wait, one of which may have taken the selection away.)
      if (put) run.keys.push({ op: { type: 'insert', text: put } });
      return false;
    }
    const spot = { ...run.frozen!, text: from };
    const field = run.field ?? run.host.focusedField();
    const ops = opsAtCaret(spot, to, field?.selectionEnd ?? spot.end);
    if (ops) {
      for (const op of ops) run.keys.push({ op });
      return false;
    }
    if (isLeft) {
      // The text stays in its block while the caret goes on: into the one that Enter makes, say.
      // (The same word corrected again is as it was corrected last.)
      const others = run.corrections.filter((known) => isApart(from, known.to, to));
      run.corrections = [...others, { from, to }];
      return false;
    }
    const place = (at: number) => placeInReading(from, at, to);
    const changed = { text: to, start: place(spot.start), end: place(spot.end) };
    run.frozen = { ...run.frozen!, ...asNoteReads(from, changed, run.frozen!.text) };
    return true;
  }

  setComposing(blockId: string, composing: boolean) {
    const run = this.runOf(blockId);
    if (!run) return;
    if (composing) {
      // (Its text is read there when the field goes before the end.)
      run.field = run.host.focusedField();
      run.fieldOf = blockId;
      run.composedIn = run.field?.value ?? '';
    }
    run.isComposing = composing;
    if (!composing && run.after) this.land(run, run.after);
  }

  leave(blockId: string): boolean {
    const run = this.runOf(blockId);
    if (!run) return false;
    this.leaveAny();
    // (What `back` found in the field is saved by the steps it waited for.)
    return run.kind === 'back' || this.left.has(run);
  }

  /** Whether keys pressed in the block are carried out still, after it was left. */
  goesOnIn(pageId: string, blockId: string): boolean {
    return Array.from(this.left).some((run) => run.host.pageId === pageId && run.blockId === blockId);
  }

  /** Whether `text`, typed into a block that was left, is saved with the steps on their way. */
  hasLeft(visit: number, blockId: string, text: string): boolean {
    return Array.from(this.left).some(
      (run) => run.host.visit === visit && run.blockId === blockId && run.now().text === text,
    );
  }

  /** The caret is in `blockId` now. */
  leaveOthers(blockId: string) {
    if (this.run?.blockId !== blockId) this.leaveAny();
  }

  /** The caret goes to another place, or the view goes away. */
  leaveAny() {
    const { run } = this;
    if (!run) return;
    this.run = null;
    // (The block of any other step stays, and what is typed into it is saved as after any blur.)
    const isIdle = run.kind === 'back' && isUntouched(run) && !run.isComposing;
    if (isIdle || (!run.frozen && !TAKES_TEXT.has(run.kind))) {
      run.isReleased = true;
      // (What it has sent already is known until it is in the note.)
      const { text } = run.now();
      const isSent = () => run.saved === null && !run.host.isInNote(run.blockId, text);
      if (!isIdle) textOnItsWay(run.done, () => (isSent() ? text : null));
      return;
    }
    run.holdTyping();
    // (Nothing tells the end of a composition in a field that goes with its view.)
    if (run.isComposing && run.field) this.takeChange(run, run.composedIn, run.field.value);
    if (run.kind === 'wait') {
      // (What is composed there waits as a key.)
      const { text, start, end } = run.frozen!;
      run.row = { ...run.host.takeRow(), text, start, end };
    } else if (run.kind !== 'back') run.madeFrom = run.host.leftWith(run.now());
    this.left.add(run);
    textOnItsWay(run.done, () => this.unsavedOf(run));
    if (run.after) this.land(run, run.after);
  }

  /** What the keys that wait type, which no field shows. */
  heldTexts(): string[] {
    if (!this.run) return [];
    const corrected = [correctedText(this.run) ?? []].flat();
    const { keys, frozen, field, isComposing, composedIn } = this.run;
    const composed = isComposing && frozen && field ? extractSplitChangeOps(composedIn, field.value) : [];
    const typed = typedText([...keys, ...composed.map((op) => ({ op }))]);
    return typed ? [...corrected, typed] : corrected;
  }

  /** The text a block was left with, unless it is in the note. */
  private unsavedOf(run: StepRun): string | null {
    const typed = typedText(run.keys);
    const corrected = run.hasLanded ? null : correctedText(run);
    if (corrected !== null) return `${corrected}${typed}`;
    const place = run.place ?? run.row ?? run.now();
    const { text, base } = isRow(place) ? { text: place.text, base: '' } : place;
    // (It counts as made from the text of a save as soon as that is asked for.)
    const isInNote = text === base && (isRow(place) || run.host.isInNote(place.blockId, text));
    return !isInNote ? `${text}${typed}` : typed || null;
  }

  /**
   * What a step on its way leaves behind on a page that is retired, where no answer comes any more
   * (`isRetired`): the text of its block, and what is typed in the keys that wait. (Not of a
   * field that saves its text itself.)
   */
  takeRetired(): { spot: Spot; typed: string }[] {
    const { run } = this;
    const runs = [...this.left, ...(run && this.isMoving(run.blockId) ? [run] : [])];
    // (The keys of the row need no answer.)
    return runs
      .filter(({ kind, place }) => (place ? !isRow(place) : kind !== 'wait'))
      .map((of) => {
        this.left.delete(of);
        if (of === run) this.run = null;
        const typed = typedText(of.keys);
        const { place } = of;
        if (place && !isRow(place)) return { spot: place, typed };
        const text = correctedText(of) ?? of.now().text;
        return { spot: { ...of.now(), text, base: of.sent }, typed };
      });
  }

  /**
   * The step on its way, for who waits for what is typed: `then` once it is done, when its field is
   * asked again. None when it waits for the end of a composition alone: its text is asked for then,
   * and is an unsaved one until then. (Those of a block that was left are `textOnItsWay`.)
   */
  settled(then: () => Promise<unknown>): Promise<unknown>[] {
    return this.run && !this.run.after ? [this.run.done.then(then)] : [];
  }

  private land(run: StepRun, after: AfterStep) {
    const isHere = this.run === run;
    // (Told once more, while the first answer waits for the end of a composition.)
    if (run.hasLanded || (run.after && isHere && run.isComposing)) return;
    if (run.frozen && run.field && run.isComposing && isHere && after !== 'gone') {
      const goes = typeof after === 'object' && after.fieldGoes;
      if (!goes) {
        run.after = after;
        return;
      }
      this.takeChange(run, run.composedIn, run.field.value);
    }
    run.hasLanded = true;
    const corrected = correctedText(run);
    if (corrected !== null) {
      const { from } = run.corrections[0]!;
      // (The note never had a text that was refused: it is corrected before it is sent again.)
      const isRefused = after === 'stays' && run.saved === null && run.frozen !== null;
      if (isRefused) run.frozen = { ...run.frozen!, ...asNoteReads(from, run.frozen!, corrected) };
      else run.host.correct(run.blockId, from, corrected);
    }
    if (isHere) this.run = null;
    else if (!this.left.has(run)) return;
    // (What the field of a block edited again holds is made from this, whatever it was left with.)
    if (isHere && run.kind === 'back' && run.frozen) run.host.goesOnFrom(run.blockId, run.frozen.base);
    if (after === 'gone') {
      // Nothing more is sent into a note that is closing. (What a field shows it hands over itself.)
      this.left.delete(run);
      const { text } = run.now();
      const own = isHere || text === run.sent ? '' : text;
      this.sayUnsaved(run, 'the note is locked', run.keys, own);
      return;
    }
    // (Until its keys are back in a field: what is drawn before that may take the field away.)
    this.left.add(run);
    if (isHere && this.goOn(run, after)) return;
    run.ending = this.endAway(run, after)
      .catch(run.host.report)
      .finally(() => this.left.delete(run));
    // (Those of a block that was left are known since then.)
    if (isHere) textOnItsWay(run.ending, () => this.unsavedOf(run));
  }

  private sayUnsaved(run: StepRun, why: string, keys: HeldKey[], before = '') {
    const unsaved = `${before}${typedText(keys)}`;
    if (unsaved) run.host.sayNotSaved(new Error(why), unsaved);
  }

  /** The caret goes on from there, with the keys that waited. `false`: there is no field for them. */
  private goOn(run: StepRun, after: Exclude<AfterStep, 'gone'>): boolean {
    const { host } = run;
    const field = () => host.focusedField()?.getAttribute('data-block-input');
    if (after === 'stays') {
      if (run.keys.length === 0 && run.corrections.length === 0) return this.left.delete(run);
      // (The keys are pressed in the blocks as the answer has them.)
      atOnce(() => {});
      if (!field()) return false;
      // (Where it was when they began to wait: a click since is one of the keys.)
      const [input, { frozen }] = [host.focusedField(), run];
      this.left.delete(run);
      const shown = run.corrections[0]?.from ?? frozen?.text;
      if (frozen && input && shown !== undefined && [run.blockId, run.fieldOf].includes(field()!)) {
        // (Somebody else may have changed the text it shows.)
        atOnce(() => write(input, asNoteReads(shown, frozen, input.value)));
      }
    } else {
      atOnce(() => host.show(after, run.blockId));
      if (after === 'row' ? !field() : field() !== after.blockId) return false;
      this.left.delete(run);
    }
    this.pressing = run.kind === 'wait' ? 'first' : 'later';
    try {
      this.pressAgain(run.keys, host);
    } finally {
      this.pressing = null;
    }
    return true;
  }

  private pressAgain(keys: HeldKey[], host: StepHost) {
    let isEnded = false;
    let isRowClosed = false;
    for (let at = 0; at < keys.length; at += 1) {
      const rest = keys.slice(at + 1);
      this.waiting = rest;
      isEnded ||= keys[at]!.key?.key === 'Escape';
      // (An Enter in the empty row closed it, unseen: what is typed after that opens it again.)
      if (!isEnded && isRowClosed && keys[at]!.op?.type === 'insert' && !host.focusedField()) {
        atOnce(() => host.show('row', ''));
      }
      const isInRow = host.focusedField()?.getAttribute('data-block-input') === APPEND_BLOCK_INPUT;
      // Each at once: the next one is pressed in the field as this one leaves it.
      atOnce(() => this.press(keys[at]!, host));
      if (isInRow && !host.focusedField()) isRowClosed = true;
      this.pressing = 'later';
      // (They wait for the step this key began, or were pressed after it.)
      if (this.waiting !== rest) return;
    }
    this.waiting = [];
  }

  private press({ key, op }: HeldKey, host: StepHost) {
    if (key) {
      const event = new KeyboardEvent('keydown', { ...key, bubbles: true, cancelable: true });
      (document.activeElement ?? document.body).dispatchEvent(event);
      if (event.defaultPrevented) return;
    }
    const field = host.focusedField();
    if (!op || !field) return;
    const { value: text, selectionStart: start, selectionEnd: end } = field;
    const isBackward = field.selectionDirection === 'backward';
    write(field, applyTextOp({ text, start, end, isBackward }, op));
  }

  /**
   * The rest of a run whose block nobody edits any more: its steps, and the text it leaves. Each key
   * does what it would have done there; after one that ends the typing (Escape, a command of Vim's)
   * the others had no field to go to. (Not after the Enter that closes the empty row: nobody saw that
   * yet, and what is typed next is in a row again.)
   */
  private async endAway(run: StepRun, after: Exclude<AfterStep, 'gone'>): Promise<void> {
    const { host } = run;
    let place: Spot | RowText | null = typeof after === 'object' ? after : run.now();
    const landing: { after: AfterStep } = { after: 'stays' };
    const step: StepContext = {
      now: () => place as Spot,
      isAway: () => true,
      saved: null,
      isReleased: false,
      isFollowing: false,
      holdTyping: () => {},
      land: (where) => {
        landing.after = where;
      },
    };
    if (run.row) place = run.row;
    else if (after === 'row') place = host.openRow();
    for (let key = run.keys[0]; key; run.keys.shift(), key = run.keys[0]) {
      run.place = place;
      if (!place) {
        if (key.op?.type !== 'insert') continue;
        place = host.openRow();
      }
      const asked: StepKind | 'end' | null = host.isVimCommand() ? 'end' : stepOf(key, place);
      if (asked === 'end') break;
      if (asked === null) {
        if (key.op) place = { ...place, ...applyTextOp(place, key.op) };
        continue;
      }
      if (isRow(place)) {
        place = await this.stepInRow(host, place, asked);
        continue;
      }
      landing.after = 'stays';
      // (The step sends the text first.)
      run.place = { ...place, base: place.text };
      try {
        const isSaved = await host.perform(asked, step);
        if (landing.after === 'stays' && isSaved) place = { ...place, base: place.text };
      } catch (err) {
        host.report(err);
      }
      const { after: next } = landing as { after: AfterStep };
      if (next === 'gone') {
        this.sayUnsaved(run, 'the note is locked', run.keys.slice(1));
        return;
      }
      if (next === 'row') place = host.openRow();
      else if (next !== 'stays') place = next;
    }
    run.keys = [];
    run.place = place;
    if (!place) return;
    if (isRow(place)) {
      if (place.text.trim() !== '' || place.standsFor) await host.addRow(place);
      return;
    }
    const spot = place;
    if (spot.text === spot.base) return;
    await host.save(spot).catch((err: unknown) => host.sayNotSaved(err, spot.text));
  }

  /** A key in the "add a block" row; `null` once the row is closed. */
  private async stepInRow(
    host: StepHost,
    row: RowText,
    kind: StepKind,
  ): Promise<Spot | RowText | null> {
    const isEmpty = row.text.trim() === '';
    const empty = { ...row, text: '', start: 0, end: 0, standsFor: undefined };
    const add = async () => {
      if (!isEmpty || row.standsFor) await host.addRow(row);
    };
    const indented = (by: number) => ({ ...row, indent: host.indentRow(row, by) });
    switch (kind) {
      case 'indent':
        return indented(1);
      case 'outdent':
        return indented(-1);
      case 'toggleTask':
        return { ...row, isTask: !row.isTask };
      case 'split':
        if (!isEmpty) {
          await add();
          return empty;
        }
        if (row.isTask) return { ...row, isTask: false };
        if (indented(-1).indent < row.indent) return indented(-1);
        await add();
        return null;
      case 'join':
        if (row.text !== '') return row;
        if (row.isTask) return { ...row, isTask: false };
        if (indented(-1).indent < row.indent) return indented(-1);
        await add();
        return (await host.lastSpot(row)) ?? row;
      case 'up': {
        const last = await host.lastSpot(row);
        if (!last) return row;
        await add();
        return last;
      }
      default:
        return row;
    }
  }
}
