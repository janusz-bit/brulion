/**
 * Input rules that answer late.
 *
 * A rule (`->` → `→`) is asked of the backend with the text as it was when its last character
 * was typed (`editor.inputRule`), and the answer names a span of that text. By the time it comes
 * more may have been typed — fast typing, `brulion-cli app type`, another rule's replacement. The
 * log here keeps the edits made since each question, so the answer's span is found again in the
 * text as it is now: moved by what was put in or taken out before it, untouched by what came
 * after it, and given up when its own characters were changed.
 *
 * Pure: texts in, positions out. Offsets are UTF-16 code units, as the textarea counts them.
 */

/** One change of a text: `removed` units at `start` gave way to `inserted` units. */
export interface TextEdit {
  start: number;
  removed: number;
  inserted: number;
}

export interface TextSpan {
  from: number;
  to: number;
}

function commonPrefix(a: string, b: string, limit: number): number {
  let n = 0;
  while (n < limit && a.charCodeAt(n) === b.charCodeAt(n)) n += 1;
  return n;
}

function commonSuffix(a: string, b: string, limit: number): number {
  let n = 0;
  while (n < limit && a.charCodeAt(a.length - 1 - n) === b.charCodeAt(b.length - 1 - n)) n += 1;
  return n;
}

/**
 * The edit that made `next` of `prev`; null when they are the same text.
 *
 * `caretAfter` is the collapsed caret after the edit (null when unknown or a selection): typing,
 * deleting and pasting leave it at the end of what changed, which tells a `-` put before two
 * others from one put after them. A caret the texts do not agree with is ignored.
 */
export function describeEdit(
  prev: string,
  next: string,
  caretAfter: number | null = null,
): TextEdit | null {
  if (prev === next) return null;
  if (caretAfter !== null && caretAfter >= 0 && caretAfter <= next.length) {
    const tail = next.length - caretAfter;
    if (tail <= prev.length && prev.endsWith(next.slice(caretAfter))) {
      const prevEnd = prev.length - tail;
      const start = commonPrefix(prev, next, Math.min(caretAfter, prevEnd));
      return { start, removed: prevEnd - start, inserted: caretAfter - start };
    }
  }
  const shorter = Math.min(prev.length, next.length);
  const start = commonPrefix(prev, next, shorter);
  const tail = commonSuffix(prev, next, shorter - start);
  return { start, removed: prev.length - tail - start, inserted: next.length - tail - start };
}

/**
 * Where `span` is after `edit`: as it was when the edit came at or after its end, moved when the
 * edit ended at or before its start, null when the edit changed (or put text between) its
 * characters.
 */
export function rebaseSpan(span: TextSpan, edit: TextEdit): TextSpan | null {
  if (edit.start >= span.to) return span;
  if (edit.start + edit.removed <= span.from) {
    const delta = edit.inserted - edit.removed;
    return { from: span.from + delta, to: span.to + delta };
  }
  return null;
}

/** Where the offset `offset` is once `replaceLength` units stand in place of `span`. */
export function rebaseOffset(offset: number, span: TextSpan, replaceLength: number): number {
  if (offset <= span.from) return offset;
  if (offset >= span.to) return offset + replaceLength - (span.to - span.from);
  return span.from + replaceLength;
}

/** `text` with `replace` in place of `span`, and where the selection `start`…`end` is then. */
export function replaceSpan(
  text: string,
  span: TextSpan,
  replace: string,
  selection: { start: number; end: number },
): { text: string; start: number; end: number } {
  return {
    text: `${text.slice(0, span.from)}${replace}${text.slice(span.to)}`,
    start: rebaseOffset(selection.start, span, replace.length),
    end: rebaseOffset(selection.end, span, replace.length),
  };
}

/** A place in the log: the text a rule was asked about is the text after `index` edits. */
export interface EditMark {
  epoch: number;
  index: number;
}

/**
 * The edits of one draft since the oldest question still waiting for its answer.
 *
 * `note()` every change the user makes and every rule applied; `open()` when a rule is asked,
 * `locate()` when it answers, `close()` when the answer is dealt with. A change the log was not
 * told of (a completion, a sync from outside, an undo step) shows as a text it does not know:
 * every open question is void then, and none of them is ever applied to the wrong place.
 */
export class DraftEditLog {
  private text: string | null = null;
  private edits: TextEdit[] = [];
  private epoch = 0;
  private waiting = 0;

  /** The draft went from `prev` to `next`; `edit` when the caller knows it exactly. */
  note(prev: string, next: string, caretAfter: number | null = null, edit?: TextEdit): void {
    if (this.text !== prev) {
      this.reset();
    } else if (this.waiting === 0) {
      this.edits = [];
    }
    const made = edit ?? describeEdit(prev, next, caretAfter);
    if (made) this.edits.push(made);
    this.text = next;
  }

  /** A rule is asked about the text as it is now. */
  open(): EditMark {
    this.waiting += 1;
    return { epoch: this.epoch, index: this.edits.length };
  }

  /** The answer to `mark`'s question was applied, dropped or found to be none. */
  close(mark: EditMark): void {
    if (mark.epoch === this.epoch && this.waiting > 0) this.waiting -= 1;
  }

  /** Nothing was edited since `mark` was opened, and `current` is that very text. */
  untouched(mark: EditMark, current: string): boolean {
    return mark.epoch === this.epoch && mark.index === this.edits.length && this.text === current;
  }

  /**
   * `span` of the text `mark` was opened on, in `current`; null when the draft changed behind the
   * log's back or an edit since then touched the span.
   */
  locate(mark: EditMark, span: TextSpan, current: string): TextSpan | null {
    if (mark.epoch !== this.epoch || this.text !== current) return null;
    if (span.from < 0 || span.to < span.from) return null;
    let at: TextSpan | null = span;
    for (let i = mark.index; at !== null && i < this.edits.length; i += 1) {
      at = rebaseSpan(at, this.edits[i]!);
    }
    return at !== null && at.to <= current.length ? at : null;
  }

  private reset(): void {
    this.epoch += 1;
    this.edits = [];
    this.waiting = 0;
  }
}
