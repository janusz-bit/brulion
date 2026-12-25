/**
 * What a key does to the text of a block, for keys pressed while the outliner waits for the shell
 * (`outlineSteps.ts`): between `Enter` and the new block, say.
 *
 * All offsets are UTF-16 code units, matching `<textarea>` selection offsets, while Backspace,
 * Delete, and caret stepping keep UTF-16 surrogate pairs whole.
 */

export interface SplitKeyLike {
  key: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  isComposing?: boolean;
  getModifierState?: (key: 'AltGraph') => boolean;
}

/** What of a React key event tells the key. */
export const splitKeyOf = (event: {
  key: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  nativeEvent: Pick<KeyboardEvent, 'isComposing' | 'getModifierState'>;
}): SplitKeyLike => ({
  key: event.key,
  ctrlKey: event.ctrlKey,
  metaKey: event.metaKey,
  altKey: event.altKey,
  shiftKey: event.shiftKey,
  isComposing: event.nativeEvent.isComposing,
  getModifierState: (name) => event.nativeEvent.getModifierState(name),
});

/** Where a key with Shift, Ctrl or Cmd takes the caret. */
type CaretTarget = 'left' | 'right' | 'home' | 'end' | 'wordLeft' | 'wordRight' | 'first' | 'last';

export type SplitBufferOp =
  | { type: 'insert'; text: string }
  | { type: 'backspace'; word?: boolean }
  | { type: 'delete'; word?: boolean }
  | { type: 'move'; direction: 'left' | 'right' | 'home' | 'end' | 'up' | 'down' }
  | { type: 'caret'; to: CaretTarget; selects: boolean }
  | { type: 'selectAll' }
  | { type: 'split' };

/**
 * What changes the text or moves the caret in it, and leaves the block whole. `place`: the caret was
 * put (by a click) into `of`, the text the field showed by then. `unselect`: the caret stays behind
 * what was selected.
 */
export type TextOp =
  | Exclude<SplitBufferOp, { type: 'split' }>
  | { type: 'unselect' }
  | { type: 'place'; of: string; start: number; end: number };

/** A text with the caret in it; `start` and `end` part where it is selected. */
export interface TextSpot {
  text: string;
  start: number;
  end: number;
  /** The caret is at `start` of what is selected: a key with Shift moves that end. */
  isBackward?: boolean;
}

function isHighSurrogate(code: number): boolean {
  return code >= 0xd800 && code <= 0xdbff;
}

function isLowSurrogate(code: number): boolean {
  return code >= 0xdc00 && code <= 0xdfff;
}

function previousCodePointOffset(text: string, offset: number): number {
  if (offset <= 0) return 0;
  const low = text.charCodeAt(offset - 1);
  const high = offset >= 2 ? text.charCodeAt(offset - 2) : 0;
  return offset - (isLowSurrogate(low) && isHighSurrogate(high) ? 2 : 1);
}

function nextCodePointOffset(text: string, offset: number): number {
  if (offset >= text.length) return text.length;
  const high = text.charCodeAt(offset);
  const low = offset + 1 < text.length ? text.charCodeAt(offset + 1) : 0;
  return offset + (isHighSurrogate(high) && isLowSurrogate(low) ? 2 : 1);
}

function isWordChar(ch: string): boolean {
  return /[\p{L}\p{N}_]/u.test(ch);
}

function previousWordOffset(text: string, offset: number): number {
  let i = offset;
  while (i > 0) {
    const prev = previousCodePointOffset(text, i);
    if (isWordChar(text.slice(prev, i))) break;
    i = prev;
  }
  while (i > 0) {
    const prev = previousCodePointOffset(text, i);
    if (!isWordChar(text.slice(prev, i))) break;
    i = prev;
  }
  return i;
}

function nextWordOffset(text: string, offset: number): number {
  let i = offset;
  while (i < text.length) {
    const next = nextCodePointOffset(text, i);
    if (isWordChar(text.slice(i, next))) break;
    i = next;
  }
  while (i < text.length) {
    const next = nextCodePointOffset(text, i);
    if (!isWordChar(text.slice(i, next))) break;
    i = next;
  }
  return i;
}

/**
 * Whether a `keydown` event represents a printable character (including Polish diacritics typed
 * directly, via Windows AltGr `Ctrl+Alt`, or via macOS `Option`). Control/Meta/Alt ASCII
 * shortcuts return `false`.
 */
export function isPrintableSplitKey(event: SplitKeyLike): boolean {
  if (event.metaKey) return false;
  if (Array.from(event.key).length !== 1) return false;
  if (!event.ctrlKey && !event.altKey) return true;
  // (With Alt alone too: some layouts report the AltGr of `@` and `{` as Alt.)
  if (!event.altKey) return false;
  return Boolean(event.getModifierState?.('AltGraph')) || event.key.charCodeAt(0) > 127;
}

/**
 * Classifies a `keydown` event arriving on the source block while a split RPC is in flight.
 * Returns `null` for IME / dead keys / shortcuts that must not be intercepted here.
 */
export function classifySplitKey(event: SplitKeyLike): SplitBufferOp | null {
  if (
    event.isComposing ||
    event.key === 'Process' ||
    event.key === 'Dead' ||
    event.key === 'Unidentified'
  ) {
    return null;
  }

  if (isPrintableSplitKey(event)) {
    return { type: 'insert', text: event.key };
  }

  if (event.key === 'Backspace' && !event.metaKey) {
    return { type: 'backspace', word: event.ctrlKey || event.altKey };
  }

  // (Shift+Delete is a cut.)
  const isCut = event.shiftKey && !event.ctrlKey && !event.altKey && !isMac();
  if (event.key === 'Delete' && !event.metaKey && !isCut) {
    return { type: 'delete', word: event.ctrlKey || event.altKey };
  }

  if (event.key === 'Enter' && !event.ctrlKey && !event.metaKey && !event.altKey) {
    return event.shiftKey ? { type: 'insert', text: '\n' } : { type: 'split' };
  }

  if (!event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey) {
    if (event.key === 'ArrowLeft') return { type: 'move', direction: 'left' };
    if (event.key === 'ArrowRight') return { type: 'move', direction: 'right' };
    if (event.key === 'Home') return { type: 'move', direction: 'home' };
    if (event.key === 'End') return { type: 'move', direction: 'end' };
  }

  const isMod = event.ctrlKey || event.metaKey;
  if (isMod && !event.altKey && !event.shiftKey && event.key.toLowerCase() === 'a') {
    return { type: 'selectAll' };
  }
  const to = caretTarget(event);
  return to ? { type: 'caret', to, selects: event.shiftKey } : null;
}

const isMac = (): boolean => /Mac/.test(navigator.userAgent);

/** Where the browser takes the caret with an arrow, Home or End and its modifiers. */
function caretTarget({ key, ctrlKey, metaKey, altKey }: SplitKeyLike): CaretTarget | null {
  // (Alt with an arrow goes back in the app elsewhere.)
  if (altKey && !isMac()) return null;
  const isWord = ctrlKey || altKey;
  switch (key) {
    case 'ArrowLeft':
      return metaKey ? 'home' : isWord ? 'wordLeft' : 'left';
    case 'ArrowRight':
      return metaKey ? 'end' : isWord ? 'wordRight' : 'right';
    case 'Home':
      return ctrlKey ? 'first' : 'home';
    case 'End':
      return ctrlKey ? 'last' : 'end';
  }
  return null;
}

/** The place `to` in `text`, seen from `at`. */
function placeOf(text: string, at: number, to: CaretTarget): number {
  switch (to) {
    case 'left':
      return previousCodePointOffset(text, at);
    case 'right':
      return nextCodePointOffset(text, at);
    case 'wordLeft':
      return previousWordOffset(text, at);
    case 'wordRight':
      return nextWordOffset(text, at);
    case 'home':
      return at === 0 ? 0 : text.lastIndexOf('\n', at - 1) + 1;
    case 'end': {
      const lineEnd = text.indexOf('\n', at);
      return lineEnd < 0 ? text.length : lineEnd;
    }
    case 'first':
      return 0;
    case 'last':
      return text.length;
  }
}

/**
 * Extracts buffer operations from a non-keydown `<textarea>` value change (paste, soft keyboard,
 * IME commit) by minimal prefix/suffix diffing without splitting UTF-16 surrogate pairs.
 */
export function extractSplitChangeOps(prev: string, next: string): TextOp[] {
  if (prev === next) return [];

  const shorter = Math.min(prev.length, next.length);
  let start = 0;
  while (start < shorter && prev.charCodeAt(start) === next.charCodeAt(start)) {
    start += 1;
  }

  let tail = 0;
  const maxTail = shorter - start;
  while (
    tail < maxTail &&
    prev.charCodeAt(prev.length - 1 - tail) === next.charCodeAt(next.length - 1 - tail)
  ) {
    tail += 1;
  }

  if (start > 0 && isHighSurrogate(prev.charCodeAt(start - 1))) {
    const prevLow = start < prev.length ? prev.charCodeAt(start) : 0;
    const nextLow = start < next.length ? next.charCodeAt(start) : 0;
    if (isLowSurrogate(prevLow) || isLowSurrogate(nextLow)) {
      start -= 1;
    }
  }

  if (tail > 0) {
    const prevTailStart = prev.length - tail;
    const nextTailStart = next.length - tail;
    if (
      isLowSurrogate(prev.charCodeAt(prevTailStart)) &&
      ((prevTailStart > start && isHighSurrogate(prev.charCodeAt(prevTailStart - 1))) ||
        (nextTailStart > start && isHighSurrogate(next.charCodeAt(nextTailStart - 1))))
    ) {
      tail -= 1;
    }
  }

  const removedText = prev.slice(start, prev.length - tail);
  const insertedText = next.slice(start, next.length - tail);

  // (A word replaced, by autocorrect or a suggestion of the keyboard, is taken away first.)
  const ops: TextOp[] = Array.from(removedText, () => ({ type: 'backspace' }));
  if (insertedText.length > 0) ops.push({ type: 'insert', text: insertedText });
  return ops;
}

/** The text and the caret after `op`, as a text field makes them. */
export function applyTextOp({ text, start, end, isBackward }: TextSpot, op: TextOp): TextSpot {
  const spliced = (from: number, to: number, inserted = ''): TextSpot => ({
    text: `${text.slice(0, from)}${inserted}${text.slice(to)}`,
    start: from + inserted.length,
    end: from + inserted.length,
  });
  const caret = (at: number): TextSpot => ({ text, start: at, end: at });
  switch (op.type) {
    case 'insert':
      return spliced(start, end, op.text);
    case 'place': {
      const isEnd = (place: number) => place === op.of.length;
      const at = (place: number) => (isEnd(place) ? text.length : placeInReading(op.of, place, text));
      return { text, start: at(op.start), end: at(op.end), isBackward: undefined };
    }
    case 'unselect':
      return caret(end);
    case 'selectAll':
      return { text, start: 0, end: text.length, isBackward: undefined };
    case 'caret': {
      const [fixed, moving] = isBackward ? [end, start] : [start, end];
      const at = placeOf(text, moving, op.to);
      if (!op.selects) return caret(at);
      return { text, start: Math.min(fixed, at), end: Math.max(fixed, at), isBackward: at < fixed };
    }
    case 'backspace':
      if (start !== end) return spliced(start, end);
      return spliced((op.word ? previousWordOffset : previousCodePointOffset)(text, start), end);
    case 'delete':
      if (start !== end) return spliced(start, end);
      return spliced(start, (op.word ? nextWordOffset : nextCodePointOffset)(text, end));
    case 'move': {
      const { direction } = op;
      if (direction === 'home') return caret(placeOf(text, start, 'home'));
      if (direction === 'end') return caret(placeOf(text, end, 'end'));
      if (direction === 'up' || direction === 'down') {
        const lineOf = (at: number) => (at === 0 ? 0 : text.lastIndexOf('\n', at - 1) + 1);
        const line = lineOf(start);
        const lineEnd = text.indexOf('\n', end);
        if (direction === 'up' ? line === 0 : lineEnd < 0) return { text, start, end };
        const next = direction === 'up' ? lineOf(line - 1) : lineEnd + 1;
        const nextEnd = text.indexOf('\n', next);
        return caret(Math.min(next + start - line, nextEnd < 0 ? text.length : nextEnd));
      }
      if (start !== end) return caret(direction === 'left' ? start : end);
      return caret(direction === 'left' ? previousCodePointOffset(text, start) : nextCodePointOffset(text, end));
    }
  }
}

/** The place in `line` that is `at` in `typed`: what a line lost it lost at its start, or in one place. */
function placeInLine(typed: string, at: number, line: string): number {
  if (typed.endsWith(line)) return Math.max(0, at - (typed.length - line.length));
  const shorter = Math.min(typed.length, line.length);
  let same = 0;
  while (same < shorter && typed[same] === line[same]) same += 1;
  if (at <= same) return at;
  let tail = 0;
  while (tail < shorter - same && typed.at(-1 - tail) === line.at(-1 - tail)) tail += 1;
  return at >= typed.length - tail ? line.length - (typed.length - at) : same;
}

/**
 * The place in `reads` that is `at` in `typed`, the text as it was typed. The note reads some texts
 * another way: "TODO kup mleko" is a task that reads "kup mleko", "- a" typed as a list item reads
 * "a", its next lines without the blanks before them, and a task that is ticked gets its date.
 */
export function placeInReading(typed: string, at: number, reads: string): number {
  if (typed === reads) return Math.max(0, Math.min(at, reads.length));
  const typedLines = typed.split('\n');
  const readLines = reads.split('\n');
  if (typedLines.length !== readLines.length) {
    return Math.max(0, reads.length - Math.max(0, typed.length - at));
  }
  const before = typed.slice(0, at).split('\n');
  const row = before.length - 1;
  const column = placeInLine(typedLines[row]!, before[row]!.length, readLines[row]!);
  return readLines.slice(0, row).reduce((sum, line) => sum + line.length + 1, column);
}

/**
 * What an editor that saved `sent` holds `now`, made over into the text the note reads for it: with
 * what was typed since the save, and the caret where it was in it.
 */
export function asNoteReads(sent: string, now: TextSpot, reads: string): TextSpot {
  if (sent === reads) return now;
  const place = (at: number) => placeInReading(sent, at, reads);
  const { text } = now;
  let from = 0;
  while (from < Math.min(sent.length, text.length) && sent[from] === text[from]) from += 1;
  let tail = 0;
  const maxTail = Math.min(sent.length, text.length) - from;
  while (tail < maxTail && sent[sent.length - 1 - tail] === text[text.length - 1 - tail]) tail += 1;
  const typed = text.slice(from, text.length - tail);
  const [start, end] = [place(from), place(sent.length - tail)];
  const caret = (at: number) => {
    if (at <= from) return place(at);
    if (at <= from + typed.length) return start + (at - from);
    return start + typed.length + place(at - text.length + sent.length) - end;
  };
  return {
    text: `${reads.slice(0, start)}${typed}${reads.slice(end)}`,
    start: caret(now.start),
    end: caret(now.end),
  };
}

/** Longer texts (their lengths multiplied) are not compared character by character by `mergedOver`. */
const MAX_COMPARED = 2000 * 2000;

/** The start and the end of the stretch of `from` that `to` has otherwise. */
function changedStretch(from: string[], to: string[]): [number, number] {
  const shorter = Math.min(from.length, to.length);
  let start = 0;
  while (start < shorter && from[start] === to[start]) start += 1;
  let tail = 0;
  while (tail < shorter - start && from.at(-1 - tail) === to.at(-1 - tail)) tail += 1;
  return [start, from.length - tail];
}

/** Whether `one` and `other` have other words of `from` changed. */
export function isApart(from: string, one: string, other: string): boolean {
  const [start, end] = changedStretch([...from], [...one]);
  const [otherStart, otherEnd] = changedStretch([...from], [...other]);
  return end < otherStart || otherEnd < start;
}

/** For each character of `from` whether `to` still has it, and what `to` has before it (or at the end). */
interface Edits {
  isKept: boolean[];
  added: string[][];
}

const joinEdits = (...parts: Edits[]): Edits =>
  parts.reduce((all, { isKept, added }) => ({
    isKept: [...all.isKept, ...isKept],
    added: [...all.added.slice(0, -1), [...all.added.at(-1)!, ...added[0]!], ...added.slice(1)],
  }));

const sameText = (text: string[]): Edits => ({ isKept: text.map(() => true), added: [[], ...text.map(() => [])] });

/** The edits when all of `from` is in `to` in one piece: `to` has more around it. */
function editsAround(from: string[], to: string[]): Edits | null {
  for (let at = 0; at + from.length <= to.length; at += 1) {
    if (!from.every((character, n) => to[at + n] === character)) continue;
    const [before, after] = [to.slice(0, at), to.slice(at + from.length)];
    return joinEdits({ isKept: [], added: [before] }, sameText(from), { isKept: [], added: [after] });
  }
  return null;
}

/**
 * What was typed is at one place most often, or around what was there: that is tried first, for a
 * letter that is there twice has no place of its own.
 */
function editsOf(from: string[], to: string[]): Edits {
  const [start, end] = changedStretch(from, to);
  const between = (first: number, last: number, edits: (a: string[], b: string[]) => Edits | null) => {
    const inner = edits(from.slice(first, last), to.slice(first, to.length - (from.length - last)));
    return inner && joinEdits(sameText(from.slice(0, first)), inner, sameText(from.slice(last)));
  };
  return (
    between(0, from.length, editsAround) ??
    between(start, from.length, editsAround) ??
    between(0, end, editsAround) ??
    between(start, end, editsAround) ??
    between(start, end, comparedEdits)!
  );
}

/** By the longest common subsequence. */
function comparedEdits(from: string[], to: string[]): Edits {
  const [rows, columns] = [from.length, to.length];
  const width = columns + 1;
  // The length of the longest common subsequence of what follows.
  const common = new Uint32Array((rows + 1) * width);
  for (let i = rows - 1; i >= 0; i -= 1) {
    for (let j = columns - 1; j >= 0; j -= 1) {
      common[i * width + j] =
        from[i] === to[j]
          ? common[(i + 1) * width + j + 1]! + 1
          : Math.max(common[(i + 1) * width + j]!, common[i * width + j + 1]!);
    }
  }
  const isKept: boolean[] = [];
  const added: string[][] = [[]];
  for (let i = 0, j = 0; i < rows || j < columns; ) {
    if (i < rows && j < columns && from[i] === to[j]) {
      isKept.push(true);
      added.push([]);
      i += 1;
      j += 1;
    } else if (j < columns && (i === rows || common[i * width + j + 1]! >= common[(i + 1) * width + j]!)) {
      added.at(-1)!.push(to[j]!);
      j += 1;
    } else {
      isKept.push(false);
      added.push([]);
      i += 1;
    }
  }
  return { isKept, added };
}

/**
 * `now`, typed over `from`, with the changes that made `to` of `from` meanwhile: what either added is
 * there, what either took away is not, and the caret is where it was in what was typed. `null`: the
 * texts are too long to compare, and not changed in two places of their own.
 */
export function mergedOver(from: string, now: TextSpot, to: string): TextSpot | null {
  const [old, typed, other] = [from, now.text, to].map((text) => Array.from(text)) as [
    string[],
    string[],
    string[],
  ];
  if (old.length * Math.max(typed.length, other.length) > MAX_COMPARED) {
    const [start, end] = changedStretch(old, typed);
    const [otherStart, otherEnd] = changedStretch(old, other);
    return end <= otherStart || otherEnd <= start ? asNoteReads(from, now, to) : null;
  }
  const mine = editsOf(old, typed);
  const theirs = editsOf(old, other);
  let text = '';
  // How much of `now.text` is dealt with, in the units of the caret.
  let done = 0;
  const caret = { start: now.start === 0 ? 0 : -1, end: now.end === 0 ? 0 : -1 };
  const pass = (character: string) => {
    done += character.length;
    if (caret.start < 0 && done >= now.start) caret.start = text.length;
    if (caret.end < 0 && done >= now.end) caret.end = text.length;
  };
  for (let at = 0; at <= old.length; at += 1) {
    for (const character of mine.added[at]!) {
      text += character;
      pass(character);
    }
    text += theirs.added[at]!.join('');
    if (at === old.length) break;
    if (mine.isKept[at] && theirs.isKept[at]) text += old[at]!;
    if (mine.isKept[at]) pass(old[at]!);
  }
  return { text, start: Math.max(0, caret.start), end: Math.max(0, caret.end) };
}
