import { describe, expect, it } from 'vitest';
import {
  DraftEditLog,
  describeEdit,
  rebaseOffset,
  rebaseSpan,
  replaceSpan,
  type TextEdit,
} from './inputRuleRebase';

/** `edit` done to `text`, filling what it inserts from `next`. */
function redo(text: string, next: string, edit: TextEdit): string {
  return (
    text.slice(0, edit.start) +
    next.slice(edit.start, edit.start + edit.inserted) +
    text.slice(edit.start + edit.removed)
  );
}

describe('describeEdit', () => {
  it('is null for the same text', () => {
    expect(describeEdit('zażółć', 'zażółć', 3)).toBeNull();
  });

  it('finds a character typed at the end, in the middle and at the start', () => {
    expect(describeEdit('a -', 'a ->', 4)).toEqual({ start: 3, removed: 0, inserted: 1 });
    expect(describeEdit('żółw', 'żóółw', 3)).toEqual({ start: 2, removed: 0, inserted: 1 });
    expect(describeEdit('gęś', 'Ągęś', 1)).toEqual({ start: 0, removed: 0, inserted: 1 });
  });

  it('tells by the caret where one of several equal characters was put', () => {
    // `a--` with a third `-`: before the two, between them, after them.
    expect(describeEdit('a--', 'a---', 2)).toEqual({ start: 1, removed: 0, inserted: 1 });
    expect(describeEdit('a--', 'a---', 3)).toEqual({ start: 2, removed: 0, inserted: 1 });
    expect(describeEdit('a--', 'a---', 4)).toEqual({ start: 3, removed: 0, inserted: 1 });
  });

  it('finds Backspace and Delete', () => {
    expect(describeEdit('a ->', 'a -', 3)).toEqual({ start: 3, removed: 1, inserted: 0 });
    // Delete: the caret stays before what went away.
    expect(describeEdit('żółć', 'żłć', 1)).toEqual({ start: 1, removed: 1, inserted: 0 });
    // One of two equal letters, the first by Delete or the second by Backspace.
    expect(describeEdit('aab', 'ab', 0)).toEqual({ start: 0, removed: 1, inserted: 0 });
    expect(describeEdit('aab', 'ab', 1)).toEqual({ start: 1, removed: 1, inserted: 0 });
  });

  it('finds a selection typed or pasted over', () => {
    expect(describeEdit('ala ma kota', 'ala ma żółwia', 13)).toEqual({
      start: 7,
      removed: 4,
      inserted: 6,
    });
    expect(describeEdit('ala ma kota', 'ala i kota', 5)).toEqual({
      start: 4,
      removed: 2,
      inserted: 1,
    });
  });

  it('counts an emoji as its two code units', () => {
    expect(describeEdit('a 🚀', 'a 🚀🚀', 6)).toEqual({ start: 4, removed: 0, inserted: 2 });
  });

  it('does without a caret, and ignores one the texts do not agree with', () => {
    expect(describeEdit('a ->', 'a -> ()', null)).toEqual({ start: 4, removed: 0, inserted: 3 });
    // The caret sits between the brackets: the text after it is not all old text.
    expect(describeEdit('a ->', 'a -> ()', 6)).toEqual({ start: 4, removed: 0, inserted: 3 });
    expect(describeEdit('abc', 'xyz', 99)).toEqual({ start: 0, removed: 3, inserted: 3 });
    expect(describeEdit('abc', 'abcd', -1)).toEqual({ start: 3, removed: 0, inserted: 1 });
  });

  it('always names an edit that makes the new text of the old', () => {
    const cases: Array<[string, string, number | null]> = [
      ['', 'ż', 1],
      ['ż', '', 0],
      ['a--', 'a---', 2],
      ['aaa', 'aa', 1],
      ['aaa', 'aaaa', null],
      ['zażółć gęślą', 'zażółć -> gęślą', 9],
      ['abcabc', 'abc', null],
      ['abc', 'abcabc', 4],
      ['x\ny', 'x\n\ny', 2],
    ];
    for (const [prev, next, caret] of cases) {
      const edit = describeEdit(prev, next, caret);
      expect(edit, `${prev} → ${next}`).not.toBeNull();
      expect(redo(prev, next, edit!), `${prev} → ${next}`).toBe(next);
    }
  });
});

describe('rebaseSpan', () => {
  const span = { from: 2, to: 4 };

  it('stays for an edit at or after its end', () => {
    expect(rebaseSpan(span, { start: 4, removed: 0, inserted: 2 })).toEqual(span);
    expect(rebaseSpan(span, { start: 4, removed: 3, inserted: 0 })).toEqual(span);
    expect(rebaseSpan(span, { start: 9, removed: 1, inserted: 1 })).toEqual(span);
  });

  it('moves with an edit that ends at or before its start', () => {
    expect(rebaseSpan(span, { start: 0, removed: 0, inserted: 3 })).toEqual({ from: 5, to: 7 });
    expect(rebaseSpan(span, { start: 2, removed: 0, inserted: 1 })).toEqual({ from: 3, to: 5 });
    expect(rebaseSpan(span, { start: 0, removed: 2, inserted: 0 })).toEqual({ from: 0, to: 2 });
    expect(rebaseSpan(span, { start: 1, removed: 1, inserted: 4 })).toEqual({ from: 5, to: 7 });
  });

  it('is lost to an edit of its own characters', () => {
    expect(rebaseSpan(span, { start: 3, removed: 0, inserted: 1 })).toBeNull();
    expect(rebaseSpan(span, { start: 3, removed: 1, inserted: 0 })).toBeNull();
    expect(rebaseSpan(span, { start: 2, removed: 1, inserted: 0 })).toBeNull();
    expect(rebaseSpan(span, { start: 1, removed: 2, inserted: 0 })).toBeNull();
    expect(rebaseSpan(span, { start: 0, removed: 9, inserted: 1 })).toBeNull();
    expect(rebaseSpan(span, { start: 3, removed: 5, inserted: 2 })).toBeNull();
  });
});

describe('rebaseOffset and replaceSpan', () => {
  it('keeps an offset on the character it was on', () => {
    const span = { from: 2, to: 4 };
    expect(rebaseOffset(0, span, 1)).toBe(0);
    expect(rebaseOffset(2, span, 1)).toBe(2);
    expect(rebaseOffset(3, span, 1)).toBe(3);
    expect(rebaseOffset(4, span, 1)).toBe(3);
    expect(rebaseOffset(6, span, 1)).toBe(5);
    // A longer replacement moves what follows the other way.
    expect(rebaseOffset(6, span, 5)).toBe(9);
    expect(rebaseOffset(3, span, 5)).toBe(7);
  });

  it('replaces the span and moves the selection with the text', () => {
    expect(replaceSpan('żółć -> gęś', { from: 5, to: 7 }, '→', { start: 11, end: 11 })).toEqual({
      text: 'żółć → gęś',
      start: 10,
      end: 10,
    });
    expect(replaceSpan('a -> żółw', { from: 2, to: 4 }, '→', { start: 1, end: 9 })).toEqual({
      text: 'a → żółw',
      start: 1,
      end: 8,
    });
  });
});

describe('DraftEditLog', () => {
  /** Types `text` at the end of what the log knows, a character at a time. */
  function typeInto(log: DraftEditLog, from: string, text: string): string {
    let current = from;
    for (const ch of text) {
      log.note(current, current + ch, current.length + ch.length);
      current += ch;
    }
    return current;
  }

  it('finds a span as it was when only later text was typed', () => {
    const log = new DraftEditLog();
    const asked = typeInto(log, '', 'a ->');
    const mark = log.open();
    const now = typeInto(log, asked, ' zażółć');
    expect(log.locate(mark, { from: 2, to: 4 }, now)).toEqual({ from: 2, to: 4 });
  });

  it('moves a later span by an earlier rule that was applied', () => {
    const log = new DraftEditLog();
    let text = typeInto(log, '', 'a ->');
    const arrow = log.open();
    text = typeInto(log, text, ' b --');
    const dash = log.open();
    text = typeInto(log, text, ' c');

    const arrowAt = log.locate(arrow, { from: 2, to: 4 }, text)!;
    const afterArrow = replaceSpan(text, arrowAt, '→', { start: text.length, end: text.length });
    log.close(arrow);
    log.note(text, afterArrow.text, null, { start: 2, removed: 2, inserted: 1 });
    expect(afterArrow.text).toBe('a → b -- c');

    expect(log.locate(dash, { from: 7, to: 9 }, afterArrow.text)).toEqual({ from: 6, to: 8 });
  });

  it('finds nothing once the span was typed into, or the text changed unseen', () => {
    const log = new DraftEditLog();
    const asked = typeInto(log, '', 'a ->');
    const mark = log.open();
    log.note(asked, 'a -ż>', 4);
    expect(log.locate(mark, { from: 2, to: 4 }, 'a -ż>')).toBeNull();

    const other = new DraftEditLog();
    const text = typeInto(other, '', 'a ->');
    const waiting = other.open();
    // The draft is another text than the log saw last.
    expect(other.locate(waiting, { from: 2, to: 4 }, 'x ->')).toBeNull();
    // A change from a text the log does not know voids every open question.
    other.note('x ->', 'x -> y', 6);
    expect(other.locate(waiting, { from: 2, to: 4 }, 'x -> y')).toBeNull();
    expect(text).toBe('a ->');
  });

  it('knows a text nothing was done to since the question', () => {
    const log = new DraftEditLog();
    const asked = typeInto(log, '', 'gęś ->');
    const mark = log.open();
    expect(log.untouched(mark, asked)).toBe(true);
    expect(log.untouched(mark, 'gęś -> ')).toBe(false);
    const now = typeInto(log, asked, ' ');
    expect(log.untouched(mark, now)).toBe(false);
  });

  it('refuses a span that does not fit the text', () => {
    const log = new DraftEditLog();
    const text = typeInto(log, '', 'ab');
    const mark = log.open();
    expect(log.locate(mark, { from: 1, to: 9 }, text)).toBeNull();
    expect(log.locate(mark, { from: -1, to: 1 }, text)).toBeNull();
    expect(log.locate(mark, { from: 2, to: 1 }, text)).toBeNull();
  });

  it('keeps the edits a waiting question needs and forgets the rest', () => {
    const log = new DraftEditLog();
    let text = typeInto(log, '', 'zażółć ->');
    const first = log.open();
    text = typeInto(log, text, ' gęślą');
    expect(log.locate(first, { from: 7, to: 9 }, text)).toEqual({ from: 7, to: 9 });
    log.close(first);
    // Nobody waits: the next question starts from a short log, and still finds its place.
    text = typeInto(log, text, ' --');
    const second = log.open();
    text = typeInto(log, text, ' jaźń');
    expect(log.locate(second, { from: 16, to: 18 }, text)).toEqual({ from: 16, to: 18 });
  });
});
