import { describe, expect, it } from 'vitest';
import {
  applyTextOp,
  asNoteReads,
  classifySplitKey,
  extractSplitChangeOps,
  isPrintableSplitKey,
  placeInReading,
  type SplitKeyLike,
  type TextOp,
  type TextSpot,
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

  it('does to a text what a field does: letters, whole characters and words, the caret by lines', () => {
    const drawn = ({ text, start, end }: TextSpot) =>
      start === end
        ? `${text.slice(0, start)}|${text.slice(start)}`
        : `${text.slice(0, start)}[${text.slice(start, end)}]${text.slice(end)}`;
    const spotOf = (text: string): TextSpot => {
      const plain = text.replace(/[[\]|]/g, '');
      const start = text.search(/[[|]/);
      return { text: plain, start, end: text.includes(']') ? text.indexOf(']') - 1 : start };
    };
    const cases: Array<[string, TextOp, string]> = [
      ['|Ogon', { type: 'insert', text: 'Żółć ' }, 'Żółć |Ogon'],
      ['Ża[ba]Ogon', { type: 'insert', text: 'ł' }, 'Żał|Ogon'],
      ['|Ogon', { type: 'backspace' }, '|Ogon'],
      ['Żółć 🚀|x', { type: 'backspace' }, 'Żółć |x'],
      ['Żółć gęślą |Ogon', { type: 'backspace', word: true }, 'Żółć |Ogon'],
      ['Żó[łć ]Ogon', { type: 'backspace' }, 'Żó|Ogon'],
      ['Żół|🚀x', { type: 'delete' }, 'Żół|x'],
      ['Żół|ć gęś', { type: 'delete', word: true }, 'Żół| gęś'],
      ['Żół|', { type: 'delete' }, 'Żół|'],
      ['Żó[łć] x', { type: 'delete' }, 'Żó| x'],
      ['ala\nma ko|ta\ni psa', { type: 'move', direction: 'home' }, 'ala\n|ma kota\ni psa'],
      ['|ala', { type: 'move', direction: 'home' }, '|ala'],
      ['ala\nma ko|ta\ni psa', { type: 'move', direction: 'end' }, 'ala\nma kota|\ni psa'],
      ['a🚀|b', { type: 'move', direction: 'left' }, 'a|🚀b'],
      ['a|🚀b', { type: 'move', direction: 'right' }, 'a🚀|b'],
      ['a[la] ma', { type: 'move', direction: 'left' }, 'a|la ma'],
      ['a[la] ma', { type: 'move', direction: 'right' }, 'ala| ma'],
    ];
    for (const [before, op, after] of cases) {
      expect(drawn(applyTextOp(spotOf(before), op)), `${before} ${JSON.stringify(op)}`).toBe(after);
    }
  });
});

describe('a text the note reads another way than it was typed', () => {
  it.each([
    // typed, with the caret; what the note reads, with the caret where it belongs
    ['TODO kup| mleko', 'kup| mleko'],
    ['[ ] żół|w', 'żół|w'],
    ['- [ ] kup|', 'kup|'],
    ['TO|DO kup', '|kup'],
    ['TODO |kup', '|kup'],
    ['- kup\n  drugi wi|ersz\n  ostatni', 'kup\ndrugi wi|ersz\nostatni'],
    ['- kup\n |  drugi', 'kup\n|drugi'],
    ['zwykły| tekst', 'zwykły| tekst'],
    ['kup| mleko', 'kup| mleko ✅ 2026-12-24'],
    ['kup ✅ 2026-12-24 ml|eko', 'kup ml|eko'],
    ['kup ✅ 20|26-12-24 mleko', 'kup |mleko'],
    // (Read as something else altogether: counted from the end.)
    ['a\nb\nżół|w', 'żół|w'],
  ])('%j keeps its place in it', (typed, reads) => {
    const [text, now] = [typed.replace('|', ''), reads.replace('|', '')];
    expect(placeInReading(text, typed.indexOf('|'), now)).toBe(reads.indexOf('|'));
  });

  it.each([
    // saved, what the editor holds now, what the note reads; the editor made over
    ['TODO kup', 'TODO kup|', 'kup', 'kup|'],
    ['TODO kup', 'TODO kup mleko|', 'kup', 'kup mleko|'],
    ['TODO kup', 'TODO |kup', 'kup', '|kup'],
    ['TODO kup', 'TODO ż|kup', 'kup', 'ż|kup'],
    ['TODO kup', 'ż|TODO kup', 'kup', 'ż|kup'],
    ['TODO kup', 'TODO k|p', 'kup', 'k|p'],
    ['kup', 'kup| mleko', 'kup', 'kup| mleko'],
  ])('%j typed on as %j', (sent, held, reads, expected) => {
    const at = held.indexOf('|');
    const now = asNoteReads(sent, { text: held.replace('|', ''), start: at, end: at }, reads);
    expect(`${now.text.slice(0, now.start)}|${now.text.slice(now.start)}`).toBe(expected);
    expect(now.end).toBe(now.start);
  });
});
