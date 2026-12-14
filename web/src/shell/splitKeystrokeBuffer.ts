/**
 * Pure keystroke buffer for typing that arrives between pressing `Enter` to split a block
 * and the newly created block receiving DOM focus (`BlockOutliner` / `BlockItem`).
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

export type SplitBufferOp =
  | { type: 'insert'; text: string }
  | { type: 'backspace'; word?: boolean }
  | { type: 'delete'; word?: boolean }
  | { type: 'move'; direction: 'left' | 'right' | 'home' | 'end' }
  | { type: 'split' };

export interface SplitBufferApplied {
  /** Final initial draft for the newly created block (buffered prefix + moved split tail). */
  text: string;
  /** Caret offset right after the buffered edits (before any moved split tail). */
  caret: number;
  /** Whether the buffered edits modified the newly created block relative to `tail`. */
  hasBufferedEdits: boolean;
}

/**
 * Controller shared by `BlockOutliner` with `BlockItem` so keystrokes and IME compositions
 * arriving during an in-flight `splitBlock` RPC are captured synchronously without waiting
 * for a React re-render.
 */
export interface BlockSplitCapture {
  isCapturing: (blockId: string) => boolean;
  applyOp: (blockId: string, op: SplitBufferOp) => boolean;
  setComposing: (blockId: string, composing: boolean) => void;
  cancel: (blockId: string) => void;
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
  if (event.ctrlKey && event.altKey) {
    return Boolean(event.getModifierState?.('AltGraph')) || event.key.charCodeAt(0) > 127;
  }
  return event.altKey && !event.ctrlKey && event.key.charCodeAt(0) > 127;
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

  if (event.key === 'Delete' && !event.metaKey) {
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

  return null;
}

/**
 * Extracts buffer operations from a non-keydown `<textarea>` value change (paste, soft keyboard,
 * IME commit) by minimal prefix/suffix diffing without splitting UTF-16 surrogate pairs.
 */
export function extractSplitChangeOps(prev: string, next: string): SplitBufferOp[] {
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

  if (insertedText.length > 0) {
    return [{ type: 'insert', text: insertedText }];
  }
  if (removedText.length > 0) {
    const count = Array.from(removedText).length;
    return Array.from({ length: count }, () => ({ type: 'backspace' as const }));
  }
  return [];
}

interface BufferSegment {
  text: string;
  caret: number;
}

/**
 * Stateful buffer holding keystrokes (and optional chained `Enter` splits) typed for the
 * not-yet-focused new block while `splitBlock` is in flight.
 */
export class SplitKeystrokeBuffer {
  private segments: BufferSegment[] = [{ text: '', caret: 0 }];

  apply(op: SplitBufferOp): void {
    const current = this.segments[this.segments.length - 1]!;
    switch (op.type) {
      case 'insert': {
        if (op.text.length === 0) return;
        current.text = `${current.text.slice(0, current.caret)}${op.text}${current.text.slice(current.caret)}`;
        current.caret += op.text.length;
        return;
      }
      case 'backspace': {
        if (current.caret > 0) {
          const target = op.word
            ? previousWordOffset(current.text, current.caret)
            : previousCodePointOffset(current.text, current.caret);
          current.text = `${current.text.slice(0, target)}${current.text.slice(current.caret)}`;
          current.caret = target;
          return;
        }
        if (this.segments.length > 1) {
          const popped = this.segments.pop()!;
          const prev = this.segments[this.segments.length - 1]!;
          prev.caret = prev.text.length;
          prev.text = `${prev.text}${popped.text}`;
        }
        return;
      }
      case 'delete': {
        if (current.caret < current.text.length) {
          const target = op.word
            ? nextWordOffset(current.text, current.caret)
            : nextCodePointOffset(current.text, current.caret);
          current.text = `${current.text.slice(0, current.caret)}${current.text.slice(target)}`;
        }
        return;
      }
      case 'move': {
        if (op.direction === 'left') {
          current.caret = previousCodePointOffset(current.text, current.caret);
        } else if (op.direction === 'right') {
          current.caret = nextCodePointOffset(current.text, current.caret);
        } else if (op.direction === 'home') {
          current.caret = 0;
        } else {
          current.caret = current.text.length;
        }
        return;
      }
      case 'split': {
        const head = current.text.slice(0, current.caret);
        const tail = current.text.slice(current.caret);
        current.text = head;
        current.caret = head.length;
        this.segments.push({ text: tail, caret: 0 });
      }
    }
  }

  hasQueuedSplit(): boolean {
    return this.segments.length > 1;
  }

  shiftLeadingSplit(): { text: string } | null {
    if (this.segments.length <= 1) return null;
    const head = this.segments.shift()!;
    return { text: head.text };
  }

  applyToTail(tail: string): SplitBufferApplied {
    const active = this.segments[this.segments.length - 1]!;
    return {
      text: `${active.text}${tail}`,
      caret: active.caret,
      hasBufferedEdits: active.text.length > 0,
    };
  }
}
