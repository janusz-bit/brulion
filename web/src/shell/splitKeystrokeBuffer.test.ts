import { describe, expect, it } from 'vitest';
import {
  classifySplitKey,
  extractSplitChangeOps,
  isPrintableSplitKey,
  SplitKeystrokeBuffer,
  type SplitKeyLike,
} from './splitKeystrokeBuffer';

function keyEvent(
  key: string,
  mods: Partial<Omit<SplitKeyLike, 'key'>> = {},
): SplitKeyLike {
  return {
    key,
    ctrlKey: false,
    metaKey: false,
    altKey: false,
    shiftKey: false,
    isComposing: false,
    ...mods,
  };
}

describe('splitKeystrokeBuffer pure helpers', () => {
  it('classifies printable characters including Polish diacritics, Windows AltGr, and macOS Option', () => {
    expect(isPrintableSplitKey(keyEvent('a'))).toBe(true);
    expect(isPrintableSplitKey(keyEvent('Ż', { shiftKey: true }))).toBe(true);
    expect(isPrintableSplitKey(keyEvent('🚀'))).toBe(true);
    // Windows AltGr (Ctrl+Alt)
    expect(isPrintableSplitKey(keyEvent('ą', { ctrlKey: true, altKey: true }))).toBe(true);
    expect(
      isPrintableSplitKey(
        keyEvent('~', {
          ctrlKey: true,
          altKey: true,
          getModifierState: (m) => m === 'AltGraph',
        }),
      ),
    ).toBe(true);
    // Global Ctrl+Alt ASCII shortcuts remain untouched
    expect(isPrintableSplitKey(keyEvent('c', { ctrlKey: true, altKey: true }))).toBe(false);
    // macOS Option+letter for non-ASCII diacritics vs ASCII Alt shortcuts
    expect(isPrintableSplitKey(keyEvent('ż', { altKey: true }))).toBe(true);
    expect(isPrintableSplitKey(keyEvent('t', { altKey: true }))).toBe(false);
    // Control / Meta shortcuts
    expect(isPrintableSplitKey(keyEvent('v', { ctrlKey: true }))).toBe(false);
    expect(isPrintableSplitKey(keyEvent('k', { metaKey: true }))).toBe(false);
  });

  it('never intercepts IME / dead / unidentified keys in classifySplitKey', () => {
    expect(classifySplitKey(keyEvent('a', { isComposing: true }))).toBeNull();
    expect(classifySplitKey(keyEvent('Enter', { isComposing: true }))).toBeNull();
    expect(classifySplitKey(keyEvent('Process'))).toBeNull();
    expect(classifySplitKey(keyEvent('Dead'))).toBeNull();
    expect(classifySplitKey(keyEvent('Unidentified'))).toBeNull();
  });

  it('classifies Backspace, Delete, Enter, Shift+Enter, and horizontal navigation keys', () => {
    expect(classifySplitKey(keyEvent('Backspace'))).toEqual({ type: 'backspace', word: false });
    expect(classifySplitKey(keyEvent('Backspace', { ctrlKey: true }))).toEqual({
      type: 'backspace',
      word: true,
    });
    expect(classifySplitKey(keyEvent('Delete'))).toEqual({ type: 'delete', word: false });
    expect(classifySplitKey(keyEvent('Enter'))).toEqual({ type: 'split' });
    expect(classifySplitKey(keyEvent('Enter', { shiftKey: true }))).toEqual({
      type: 'insert',
      text: '\n',
    });
    expect(classifySplitKey(keyEvent('ArrowLeft'))).toEqual({ type: 'move', direction: 'left' });
    expect(classifySplitKey(keyEvent('ArrowRight'))).toEqual({ type: 'move', direction: 'right' });
    expect(classifySplitKey(keyEvent('Home'))).toEqual({ type: 'move', direction: 'home' });
    expect(classifySplitKey(keyEvent('End'))).toEqual({ type: 'move', direction: 'end' });
    expect(classifySplitKey(keyEvent('Escape'))).toBeNull();
  });

  it('extracts minimal change ops without splitting UTF-16 surrogate pairs', () => {
    expect(extractSplitChangeOps('Hello', 'Hello')).toEqual([]);
    expect(extractSplitChangeOps('Hello', 'HelloŻ')).toEqual([{ type: 'insert', text: 'Ż' }]);
    expect(extractSplitChangeOps('ZażółćGęślą', 'ZażółćŻółw Gęślą')).toEqual([
      { type: 'insert', text: 'Żółw ' },
    ]);
    expect(extractSplitChangeOps('Hello', 'Hell')).toEqual([{ type: 'backspace' }]);
    expect(extractSplitChangeOps('Start 🚀', 'Start ')).toEqual([{ type: 'backspace' }]);
    // Two emojis sharing the same high surrogate (\uD83D) must stay whole
    expect(extractSplitChangeOps('😀', '😁')).toEqual([{ type: 'insert', text: '😁' }]);
  });

  it('handles typing, backspace, word-backspace, surrogate pairs, caret movement, and tail prepending', () => {
    const buf = new SplitKeystrokeBuffer();
    // Backspace on empty buffer is a safe no-op
    buf.apply({ type: 'backspace' });
    expect(buf.applyToTail('Ogon')).toEqual({
      text: 'Ogon',
      caret: 0,
      hasBufferedEdits: false,
    });

    buf.apply({ type: 'insert', text: 'Żółć 🚀x' });
    buf.apply({ type: 'backspace' }); // removes 'x'
    buf.apply({ type: 'backspace' }); // removes whole surrogate pair '🚀'
    buf.apply({ type: 'insert', text: 'gęślą ' });
    expect(buf.applyToTail('Ogon')).toEqual({
      text: 'Żółć gęślą Ogon',
      caret: 'Żółć gęślą '.length,
      hasBufferedEdits: true,
    });

    // Move left, insert, delete
    buf.apply({ type: 'move', direction: 'home' });
    buf.apply({ type: 'insert', text: 'Nowy ' });
    expect(buf.applyToTail('Ogon')).toEqual({
      text: 'Nowy Żółć gęślą Ogon',
      caret: 5,
      hasBufferedEdits: true,
    });

    buf.apply({ type: 'move', direction: 'end' });
    buf.apply({ type: 'backspace', word: true }); // removes 'gęślą '
    expect(buf.applyToTail('Ogon')).toEqual({
      text: 'Nowy Żółć Ogon',
      caret: 'Nowy Żółć '.length,
      hasBufferedEdits: true,
    });
  });

  it('supports chained Enter splits and Backspace merging across queued segments', () => {
    const buf = new SplitKeystrokeBuffer();
    buf.apply({ type: 'insert', text: 'Drugi' });
    buf.apply({ type: 'split' });
    buf.apply({ type: 'insert', text: 'Trzeci' });
    expect(buf.hasQueuedSplit()).toBe(true);

    // Backspacing all of 'Trzeci' + one more Backspace merges back into 'Drugi'
    for (let i = 0; i < 'Trzeci'.length + 1; i += 1) {
      buf.apply({ type: 'backspace' });
    }
    expect(buf.hasQueuedSplit()).toBe(false);
    expect(buf.applyToTail('')).toEqual({
      text: 'Drugi',
      caret: 5,
      hasBufferedEdits: true,
    });

    // Queue again and drain leading segment
    buf.apply({ type: 'split' });
    buf.apply({ type: 'insert', text: 'Ostatni' });
    expect(buf.shiftLeadingSplit()).toEqual({ text: 'Drugi' });
    expect(buf.hasQueuedSplit()).toBe(false);
    expect(buf.applyToTail('Tail')).toEqual({
      text: 'OstatniTail',
      caret: 7,
      hasBufferedEdits: true,
    });
  });
});
