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
 *   typed for it is still carried out and saved, without taking the keyboard back.
 * * A step that is refused changes nothing: the keys after it go into the block as it is.
 *
 * `BlockOutliner` gives the steps themselves (`StepHost.perform`); `BlockItem` asks where a key goes.
 */
import { flushSync } from 'react-dom';
import type { EditorBlock } from '@/rpc';
import {
  applyTextOp,
  classifySplitKey,
  extractSplitChangeOps,
  type SplitKeyLike,
  type TextOp,
  type TextSpot,
} from './splitKeystrokeBuffer';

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
  | 'down';

/** The key that asks for a step: one that has to wait is pressed again. */
const KEY_OF: Record<StepKind, KeyboardEventInit> = {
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
  /** The note's blocks as the last answer to this run gave them. */
  answered: EditorBlock[] | null;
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
  /** Saves the text of a block nobody edits any more. */
  save: (step: StepContext, spot: Spot) => Promise<void>;
  report: (err: unknown) => void;
  /** Adds the text typed for the "add a block" row. */
  addRow: (text: string) => void;
  /** Says that `text` is in no block. */
  sayNotSaved: (err: unknown, text: string) => void;
}

/** What `BlockItem` asks. */
export interface BlockStepKeys {
  /** The keys wait: the field takes none, and shows the text the step began with. */
  isHolding: (blockId: string) => boolean;
  /** A step is on its way that may take the block away. */
  isMoving: (blockId: string) => boolean;
  /** Keeps a key that waits. `false`: it is no key of the editor's (`isCommand`: one of Vim's). */
  holdKey: (blockId: string, event: SplitKeyLike, isCommand?: boolean) => boolean;
  /** Keeps a change of the text that came without a key (a paste, an input method). */
  holdOp: (blockId: string, op: TextOp) => void;
  setComposing: (blockId: string, composing: boolean) => void;
  /** The field is left. `true`: what was typed into it is saved with the steps on their way. */
  leave: (blockId: string) => boolean;
}

interface StepRun extends StepContext {
  kind: StepKind;
  /** Of the page the step was taken on, whichever is shown by its end. */
  host: StepHost;
  blockId: string;
  field: HTMLTextAreaElement | null;
  /** The steps and the text left to do once the block was left. */
  ending: Promise<void>;
  /** What the field held when the keys began to wait, or when it was left. */
  frozen: Spot | null;
  keys: HeldKey[];
  isComposing: boolean;
  /** The answer that waits for the end of a composition in the field. */
  after: AfterStep | null;
  hasLanded: boolean;
  done: Promise<unknown>;
}

const EDITOR_KEYS = new Set(['Enter', 'Tab', 'Escape', 'ArrowUp', 'ArrowDown']);
const EDITOR_SHORTCUTS = new Set(['z', 'y', '.', 'enter']);

/** The step a waiting key asks for when it is not pressed again in a field, or `null`. */
function stepOf({ key }: HeldKey, spot: Spot): StepKind | null {
  if (!key || key.ctrlKey || key.metaKey || key.altKey) return null;
  if (key.key === 'Enter' && !key.shiftKey) return 'split';
  if (key.key === 'Tab') return key.shiftKey ? 'outdent' : 'indent';
  if (key.key === 'Backspace' && spot.start === 0 && spot.end === 0) return 'join';
  return null;
}

const typedText = (keys: HeldKey[]) =>
  keys.map(({ op }) => (op?.type === 'insert' ? op.text : '')).join('');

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

  constructor(private readonly host: () => StepHost) {}

  /**
   * Takes a step from `spot`. `null`: another one is on its way, the key waits for it. Otherwise
   * whether the text is in the note, once that is known; a failure is told here.
   */
  begin(
    kind: StepKind,
    spot: Spot,
    field: HTMLTextAreaElement | null,
  ): Promise<boolean> | null {
    if (this.run?.blockId === spot.blockId) {
      this.hold(this.run, { key: KEY_OF[kind], ...OP_OF[kind] });
      return null;
    }
    this.leaveAny();
    const run: StepRun = {
      kind,
      host: this.host(),
      blockId: spot.blockId,
      field,
      frozen: null,
      keys: this.waiting,
      answered: null,
      isComposing: false,
      after: null,
      hasLanded: false,
      ending: Promise.resolve(),
      done: Promise.resolve(),
      now: () => {
        if (run.frozen) return run.frozen;
        if (!run.field) return spot;
        const { value: text, selectionStart: start, selectionEnd: end } = run.field;
        return { ...spot, text, start, end };
      },
      isAway: () => this.run !== run,
      holdTyping: () => {
        run.frozen ??= run.now();
      },
      land: (after) => this.land(run, after),
    };
    this.waiting = [];
    this.run = run;
    if (!TYPED_ON.has(kind) || run.keys.length > 0) run.holdTyping();
    const saved = this.carryOut(run);
    run.done = saved;
    return saved;
  }

  private async carryOut(run: StepRun): Promise<boolean> {
    let isSaved = false;
    try {
      isSaved = await run.host.perform(run.kind, run);
    } catch (err) {
      run.host.report(err);
    }
    this.land(run, 'stays');
    await run.ending;
    return isSaved;
  }

  isHolding(blockId: string): boolean {
    return this.run?.blockId === blockId && this.run.frozen !== null;
  }

  isMoving(blockId: string): boolean {
    return this.run?.blockId === blockId && (this.run.frozen !== null || this.run.kind === 'join');
  }

  private hold(run: StepRun, key: HeldKey) {
    run.holdTyping();
    run.keys.push(key);
  }

  holdKey(blockId: string, event: SplitKeyLike, isCommand = false): boolean {
    const { run } = this;
    if (run?.blockId !== blockId) return false;
    const typed = classifySplitKey(event);
    const op = typed && typed.type !== 'split' ? typed : undefined;
    const isShortcut =
      (event.ctrlKey || event.metaKey) && EDITOR_SHORTCUTS.has(event.key.toLowerCase());
    if (!typed && !isShortcut && !isCommand && !EDITOR_KEYS.has(event.key)) return false;
    const { key, ctrlKey, metaKey, altKey, shiftKey } = event;
    const modifierAltGraph = event.getModifierState?.('AltGraph') ?? false;
    this.hold(run, { key: { key, ctrlKey, metaKey, altKey, shiftKey, modifierAltGraph }, op });
    return true;
  }

  holdOp(blockId: string, op: TextOp) {
    if (this.run?.blockId === blockId) this.hold(this.run, { op });
  }

  setComposing(blockId: string, composing: boolean) {
    const { run } = this;
    if (run?.blockId !== blockId) return;
    run.isComposing = composing;
    if (!composing && run.after) this.land(run, run.after);
  }

  leave(blockId: string): boolean {
    const { run } = this;
    if (run?.blockId !== blockId) return false;
    this.leaveAny();
    return this.left.has(run);
  }

  /** Whether `text`, typed into a block that was left, is saved with the steps on their way. */
  hasLeft(blockId: string, text: string): boolean {
    return Array.from(this.left).some((run) => run.blockId === blockId && run.now().text === text);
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
    if (!run.frozen && run.kind !== 'join') return;
    run.holdTyping();
    this.left.add(run);
    if (run.after) this.land(run, run.after);
  }

  /** The texts that no field shows and the note does not have. */
  heldTexts(): string[] {
    const runs = [...(this.run ? [this.run] : []), ...this.left];
    return runs.flatMap((run) => {
      const { text, base } = run.now();
      const typed = typedText(run.keys);
      return this.left.has(run) && text !== base ? [`${text}${typed}`] : typed ? [typed] : [];
    });
  }

  /** The steps on their way; `then` when the block of the last one is edited still. */
  settled(then: () => Promise<unknown>): Promise<unknown>[] {
    const left = Array.from(this.left, (run) => run.done);
    return this.run ? [this.run.done.then(then), ...left] : left;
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
      for (const op of extractSplitChangeOps(run.frozen.text, run.field.value)) run.keys.push({ op });
    }
    run.hasLanded = true;
    if (isHere) this.run = null;
    else if (!this.left.has(run)) return;
    if (isHere && this.goOn(run, after)) return;
    this.left.add(run);
    run.ending = this.endAway(run, after).finally(() => this.left.delete(run));
  }

  /** The caret goes on from there, with the keys that waited. `false`: there is no field for them. */
  private goOn(run: StepRun, after: AfterStep): boolean {
    if (after === 'gone') return false;
    const { host } = run;
    const field = () => host.focusedField()?.getAttribute('data-block-input');
    if (after === 'stays') {
      if (run.keys.length === 0) return true;
      // (The keys are pressed in the blocks as the answer has them.)
      atOnce(() => {});
      if (!field()) return false;
    } else {
      atOnce(() => host.show(after, run.blockId));
      if (after === 'row' ? !field() : field() !== after.blockId) return false;
    }
    this.pressAgain(run.keys, host);
    return true;
  }

  private pressAgain(keys: HeldKey[], host: StepHost) {
    for (let at = 0; at < keys.length; at += 1) {
      const rest = keys.slice(at + 1);
      this.waiting = rest;
      // Each at once: the next one is pressed in the field as this one leaves it.
      atOnce(() => this.press(keys[at]!, host));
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
    const next = applyTextOp({ text, start, end }, op);
    if (next.text !== text) {
      // Past the setter React puts on the node, so that the field's own `input` handler sees it.
      const setValue = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set;
      setValue?.call(field, next.text);
    }
    field.setSelectionRange(next.start, next.end);
    if (next.text !== text) field.dispatchEvent(new InputEvent('input', { bubbles: true }));
  }

  /** The rest of a run whose block nobody edits any more: its steps, and the text it leaves. */
  private async endAway(run: StepRun, after: AfterStep): Promise<void> {
    const { host } = run;
    let spot = typeof after === 'object' ? after : run.now();
    const step = (land: StepContext['land']): StepContext => ({
      now: () => spot,
      isAway: () => true,
      answered: run.answered,
      holdTyping: () => {},
      land,
    });
    for (const [at, key] of run.keys.entries()) {
      if (after === 'gone' || after === 'row') {
        const text = typedText(run.keys.slice(at));
        if (text && after === 'row') host.addRow(text);
        // (Nothing more is sent into a note that is closing.)
        else if (text) host.sayNotSaved(new Error('the note is locked'), text);
        return;
      }
      const kind = stepOf(key, spot);
      if (!kind) {
        if (key.op) spot = { ...spot, ...applyTextOp(spot, key.op) };
        continue;
      }
      let landed: AfterStep = 'stays';
      const next = step((where) => {
        landed = where;
      });
      try {
        const isSaved = await host.perform(kind, next);
        run.answered = next.answered;
        if (isSaved) spot = { ...spot, base: spot.text };
      } catch (err) {
        host.report(err);
      }
      after = landed;
      if (typeof after === 'object') spot = after;
    }
    if (after === 'gone' || after === 'row' || spot.text === spot.base) return;
    await host.save(step(() => {}), spot).catch((err: unknown) => host.sayNotSaved(err, spot.text));
  }
}
