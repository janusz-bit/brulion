import { describe, expect, it } from 'vitest';
import {
  applyTextOp,
  asNoteReads,
  classifySplitKey,
  extractSplitChangeOps,
  isPrintableSplitKey,
  mergedOver,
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
    expect(extractSplitChangeOps('😀', '😁')).toEqual([
      { type: 'backspace' },
      { type: 'insert', text: '😁' },
    ]);
    // A word the keyboard replaces is taken away first
    const replaced = extractSplitChangeOps('teh', 'the');
    const field = { text: 'teh', start: 3, end: 3 };
    expect(replaced.reduce(applyTextOp, field)).toEqual({ text: 'the', start: 3, end: 3 });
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
      ['ala\nma ko|ta\ni', { type: 'move', direction: 'up' }, 'ala|\nma kota\ni'],
      ['ala\nma ko|ta\ni', { type: 'move', direction: 'down' }, 'ala\nma kota\ni|'],
      ['\n|ala', { type: 'move', direction: 'up' }, '|\nala'],
      ['a|la', { type: 'move', direction: 'up' }, 'a|la'],
      ['a🚀|b', { type: 'move', direction: 'left' }, 'a|🚀b'],
      ['a|🚀b', { type: 'move', direction: 'right' }, 'a🚀|b'],
      ['a[la] ma', { type: 'move', direction: 'left' }, 'a|la ma'],
      ['a[la] ma', { type: 'move', direction: 'right' }, 'ala| ma'],
      ['ala|\nma', { type: 'selectAll' }, '[ala\nma]'],
      ['żół|ć gęś', { type: 'caret', to: 'wordLeft', selects: false }, '|żółć gęś'],
      ['żół|ć gęś', { type: 'caret', to: 'wordRight', selects: true }, 'żół[ć] gęś'],
      ['a\nżół|ć', { type: 'caret', to: 'home', selects: true }, 'a\n[żół]ć'],
      ['a\nżół|ć\nb', { type: 'caret', to: 'end', selects: true }, 'a\nżół[ć]\nb'],
      ['a\nżół|ć', { type: 'caret', to: 'first', selects: false }, '|a\nżółć'],
      ['a|\nżółć', { type: 'caret', to: 'last', selects: false }, 'a\nżółć|'],
      ['a🚀|b', { type: 'caret', to: 'left', selects: true }, 'a[🚀]b'],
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

describe('mergedOver', () => {
  /** `text` with the caret at `|`. */
  const at = (text: string): TextSpot => {
    const start = text.indexOf('|');
    return { text: text.replace('|', ''), start, end: start };
  };
  const shown = ({ text, start }: TextSpot) => `${text.slice(0, start)}|${text.slice(start)}`;

  it.each([
    ['ma kota', 'ma żółtego| kota', 'nie ma kota', 'nie ma żółtego| kota'],
    ['ma kota', 'ma kota!|', 'ma kota i psa', 'ma kota!| i psa'],
    // Typed at both ends of what changed inside.
    ['ma kota', '– ma kota!|', 'ma dwa kota', '– ma dwa kota!|'],
    ['ma kota', '– |ma kota!', 'ma dwa kota i psa', '– |ma dwa kota! i psa'],
    ['ma dwa kota', '– ma kota|!', 'Ola ma dwa kota i psa', '– Ola ma kota|! i psa'],
    ['a😀b', '😁|a😀b😁', 'a😀źb', '😁|a😀źb😁'],
    ['', 'gęś|', 'ala', 'gęś|ala'],
    ['ala', '|', 'ala ma', '| ma'],
  ])('of "%s": "%s" and "%s" are "%s"', (from, typed, to, merged) => {
    expect(shown(mergedOver(from, at(typed), to)!)).toBe(merged);
  });

  it('has every letter that either added, and none that either took away', () => {
    let seed = 7;
    const random = (below: number) => {
      seed = (seed * 1103515245 + 12345) % 2147483648;
      return Math.floor((seed / 2147483648) * below);
    };
    let next = 0x4e00;
    const edit = (text: string) => {
      const letters = Array.from(text);
      const added: string[] = [];
      const gone: string[] = [];
      for (let n = 1 + random(4); n > 0; n -= 1) {
        const place = random(letters.length + 1);
        if (random(3) === 0 && place < letters.length) gone.push(...letters.splice(place, 1));
        else {
          added.push(String.fromCodePoint(next));
          letters.splice(place, 0, String.fromCodePoint(next));
          next += 1;
        }
      }
      return { text: letters.join(''), added, gone };
    };
    for (let n = 0; n < 500; n += 1) {
      const from = 'zażółćgęślą'.slice(0, random(12));
      const [mine, theirs] = [edit(from), edit(from)];
      const caret = random(mine.text.length + 1);
      const { text, start } = mergedOver(from, { text: mine.text, start: caret, end: caret }, theirs.text)!;
      const what = `${from}: ${mine.text}, ${theirs.text}: ${text}`;
      const all = [...from, ...mine.added, ...theirs.added];
      const gone = [...mine.gone, ...theirs.gone];
      // (No letter is twice in any of them.)
      expect(Array.from(text).toSorted(), what).toEqual(all.filter((c) => !gone.includes(c)).toSorted());
      const before = Array.from(mine.text.slice(0, caret)).filter((c) => text.includes(c));
      expect(start, what).toBeGreaterThanOrEqual(before.length);
      expect(before.every((c) => text.indexOf(c) < start), what).toBe(true);
    }
  });

  it('puts two very long texts together only when they were changed in places of their own', () => {
    const long = 'ab'.repeat(3000);
    expect(shown(mergedOver(long, at(`${long}y|`), `z${long}`)!)).toBe(`z${long}y|`);
    expect(mergedOver(long, at(`x${long}y|`), `${long.slice(0, 3000)}z${long.slice(3000)}`)).toBeNull();
  });

  it('stretches what is selected at the end that a key with Shift moves', () => {
    const to = (key: string) => classifySplitKey(keyEvent(key, { shiftKey: true })) as TextOp;
    const spots = ['ArrowLeft', 'ArrowLeft', 'ArrowRight', 'ArrowRight', 'ArrowRight'].reduce<TextSpot[]>(
      (all, key) => [...all, applyTextOp(all.at(-1)!, to(key))],
      [{ text: 'gęś', start: 2, end: 2 }],
    );
    expect(spots.map(({ start, end }) => [start, end])).toEqual([[2, 2], [1, 2], [0, 2], [1, 2], [2, 2], [2, 3]]);
  });

  it('knows the keys that move the caret by words or select, and leaves the app its own', () => {
    const op = (key: string, mods: Partial<SplitKeyLike>) => classifySplitKey(keyEvent(key, mods));
    expect(op('a', { ctrlKey: true })).toEqual({ type: 'selectAll' });
    expect(op('a', { metaKey: true })).toEqual({ type: 'selectAll' });
    expect(op('ArrowLeft', { ctrlKey: true })).toEqual({ type: 'caret', to: 'wordLeft', selects: false });
    expect(op('End', { ctrlKey: true, shiftKey: true })).toEqual({ type: 'caret', to: 'last', selects: true });
    expect(op('ArrowLeft', { altKey: true })).toBeNull();
    expect(op('ArrowUp', { shiftKey: true })).toBeNull();
    expect(op('b', { ctrlKey: true })).toBeNull();
  });
});
