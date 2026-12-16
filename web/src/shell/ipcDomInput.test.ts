import { afterEach, describe, expect, it, vi } from 'vitest';
import { NO_MODIFIERS, parseKeySequence, pressKey, strokesForText } from './ipcDomInput';

// Behavioural tests of the remote control's text-field helpers: what `brulion-cli app key` and
// `app type` do to a focused <input>/<textarea> when the page leaves the key to the browser.

const POLISH = 'zażółć gęślą jaźń';
const POLISH_NFD = POLISH.normalize('NFD');

const shown = () => true;

/** A lone UTF-16 surrogate: half of a character, which no edit may leave behind. */
const LONE_SURROGATE = /\p{Cs}/u;

function field(
  value: string,
  start = value.length,
  end = start,
  kind: 'input' | 'textarea' = 'input',
): HTMLInputElement | HTMLTextAreaElement {
  const el = document.createElement(kind);
  el.value = value;
  document.body.append(el);
  el.focus();
  el.setSelectionRange(start, end);
  return el;
}

/** Presses the keys of `sequence` on the focused field; answers its value and selection. */
function press(el: HTMLInputElement | HTMLTextAreaElement, sequence: string) {
  for (const stroke of parseKeySequence(sequence)) {
    pressKey(stroke, shown);
  }
  return state(el);
}

function state(el: HTMLInputElement | HTMLTextAreaElement) {
  return {
    value: el.value,
    start: el.selectionStart,
    end: el.selectionEnd,
    direction: el.selectionDirection,
  };
}

function inputEvents(el: Element): string[] {
  const heard: string[] = [];
  for (const type of ['beforeinput', 'input']) {
    el.addEventListener(type, (event) => {
      heard.push(`${event.type}:${(event as InputEvent).inputType}`);
    });
  }
  return heard;
}

afterEach(() => {
  document.body.replaceChildren();
});

describe('deleteInField: Ctrl+Backspace and Ctrl+Delete', () => {
  it('deletes the Polish word before the caret, NFC', () => {
    const el = field(POLISH);
    expect(press(el, 'Ctrl+Backspace')).toMatchObject({ value: 'zażółć gęślą ', start: 13, end: 13 });
    expect(press(el, 'Ctrl+Backspace').value).toBe('zażółć ');
    expect(press(el, 'Ctrl+Backspace').value).toBe('');
  });

  it('deletes a whole NFD Polish word: combining marks belong to the word', () => {
    // U+0328 COMBINING OGONEK, U+0307 COMBINING DOT ABOVE, U+0301 COMBINING ACUTE ACCENT.
    expect(POLISH_NFD).toContain('ą');
    expect(POLISH_NFD).toContain('ż');
    const el = field(POLISH_NFD);
    expect(press(el, 'Ctrl+Backspace').value).toBe('zażółć gęślą '.normalize('NFD'));
    expect(press(el, 'Ctrl+Backspace').value).toBe('zażółć '.normalize('NFD'));
    expect(press(el, 'Ctrl+Backspace').value).toBe('');
  });

  it('deletes a whole NFD Polish word forward with Ctrl+Delete', () => {
    const el = field(POLISH_NFD, 0);
    expect(press(el, 'Ctrl+Delete')).toMatchObject({
      value: ' gęślą jaźń'.normalize('NFD'),
      start: 0,
      end: 0,
    });
    expect(press(el, 'Ctrl+Delete').value).toBe(' jaźń'.normalize('NFD'));
    expect(press(el, 'Ctrl+Delete').value).toBe('');
  });

  it('deletes the NFC Polish word after the caret with Ctrl+Delete', () => {
    const el = field(POLISH, 7);
    expect(press(el, 'Ctrl+Delete')).toMatchObject({ value: 'zażółć  jaźń', start: 7, end: 7 });
  });

  it('stops at punctuation and skips it together with spaces first', () => {
    expect(press(field('foo.bar'), 'Ctrl+Backspace').value).toBe('foo.');
    expect(press(field('foo-bar'), 'Ctrl+Backspace').value).toBe('foo-');
    expect(press(field('słowo, '), 'Ctrl+Backspace').value).toBe('');
    expect(press(field('a!?'), 'Ctrl+Backspace').value).toBe('');
    expect(press(field('foo.bar', 0), 'Ctrl+Delete').value).toBe('.bar');
    expect(press(field('...żółw', 0), 'Ctrl+Delete').value).toBe('');
  });

  it('treats digits and underscores as word characters', () => {
    expect(press(field('x snake_case_2'), 'Ctrl+Backspace').value).toBe('x ');
    expect(press(field('rok 2026'), 'Ctrl+Backspace').value).toBe('rok ');
  });

  it('takes leading and trailing spaces with the word', () => {
    expect(press(field('jaźń   '), 'Ctrl+Backspace').value).toBe('');
    expect(press(field('a   jaźń', 1), 'Ctrl+Delete').value).toBe('a');
    expect(press(field('   '), 'Ctrl+Backspace').value).toBe('');
  });

  it('deletes only a non-empty selection, whatever the modifiers', () => {
    const el = field(POLISH, 2, 9);
    expect(press(el, 'Ctrl+Backspace')).toMatchObject({ value: 'za' + POLISH.slice(9), start: 2, end: 2 });
    const other = field(POLISH, 2, 9);
    expect(press(other, 'Ctrl+Delete')).toMatchObject({ value: 'za' + POLISH.slice(9), start: 2, end: 2 });
  });

  it('does nothing, and sends no input, at the start or the end of the field', () => {
    const atStart = field(POLISH, 0);
    const startEvents = inputEvents(atStart);
    expect(press(atStart, 'Ctrl+Backspace')).toMatchObject({ value: POLISH, start: 0, end: 0 });
    expect(startEvents).toEqual([]);

    const atEnd = field(POLISH);
    const endEvents = inputEvents(atEnd);
    expect(press(atEnd, 'Ctrl+Delete')).toMatchObject({ value: POLISH, start: POLISH.length });
    expect(endEvents).toEqual([]);

    const empty = field('');
    expect(press(empty, 'Ctrl+Backspace, Ctrl+Delete, Backspace, Delete').value).toBe('');
  });

  it('sends beforeinput and input with the direction of the deletion', () => {
    const el = field('ab cd', 2);
    const heard = inputEvents(el);
    press(el, 'Ctrl+Backspace, Ctrl+Delete');
    expect(heard).toEqual([
      'beforeinput:deleteContentBackward',
      'input:deleteContentBackward',
      'beforeinput:deleteContentForward',
      'input:deleteContentForward',
    ]);
  });

  it('leaves the field alone when the page cancels beforeinput', () => {
    const el = field(POLISH);
    el.addEventListener('beforeinput', (event) => event.preventDefault());
    expect(press(el, 'Ctrl+Backspace').value).toBe(POLISH);
  });

  it('keeps a letter outside the BMP whole and counts it as part of the word', () => {
    // 𝒜 (U+1D49C) and 𝒷 (U+1D4B7) are letters written as surrogate pairs.
    const el = field('ab 𝒜𝒷');
    expect(press(el, 'Ctrl+Backspace').value).toBe('ab ');
    expect(press(field('𝒜𝒷 cd', 0), 'Ctrl+Delete').value).toBe(' cd');
  });

  it('treats an emoji as a non-word character without splitting it', () => {
    expect(press(field('kot 👩‍💻'), 'Ctrl+Backspace').value).toBe('');
    expect(press(field('a 👍b'), 'Ctrl+Backspace').value).toBe('a 👍');
    const el = field('👨‍👩‍👧‍👦 ala', 0);
    expect(press(el, 'Ctrl+Delete').value).toBe('');
  });
});

describe('deleteInField: Backspace and Delete by character', () => {
  it('deletes one Polish letter, NFC', () => {
    const el = field(POLISH);
    expect(press(el, 'Backspace').value).toBe('zażółć gęślą jaź');
    expect(press(field(POLISH, 0), 'Delete').value).toBe('ażółć gęślą jaźń');
  });

  it('deletes an NFD letter together with its combining mark', () => {
    const el = field(POLISH_NFD);
    expect(press(el, 'Backspace').value).toBe('zażółć gęślą jaź'.normalize('NFD'));
    expect(press(el, 'Backspace').value).toBe('zażółć gęślą ja'.normalize('NFD'));
    const forward = field('ąb'.normalize('NFD'), 0);
    expect(press(forward, 'Delete').value).toBe('b');
  });

  it('deletes a surrogate pair as one character and never leaves half of it', () => {
    const el = field('a😀b😀');
    expect(el.value).toHaveLength(6);
    expect(press(el, 'Backspace')).toMatchObject({ value: 'a😀b', start: 4 });
    expect(press(el, 'ArrowLeft, Backspace')).toMatchObject({ value: 'ab', start: 1 });
    const forward = field('😀😁', 0);
    expect(press(forward, 'Delete').value).toBe('😁');
  });

  it.each([
    ['family ZWJ sequence', '👨‍👩‍👧‍👦'],
    ['technologist ZWJ sequence', '👩‍💻'],
    ['skin-tone modifier', '👍🏽'],
    ['ZWJ sequence with a skin tone', '👩🏽‍💻'],
    ['flag pair', '🇵🇱'],
    ['keycap', '1️⃣'],
  ])('deletes a whole %s with one Backspace or Delete', (_name, emoji) => {
    const back = field(`x${emoji}`);
    expect(press(back, 'Backspace')).toMatchObject({ value: 'x', start: 1 });
    const forward = field(`${emoji}x`, 0);
    expect(press(forward, 'Delete')).toMatchObject({ value: 'x', start: 0 });
  });

  it('deletes one flag of two adjacent flags', () => {
    expect(press(field('🇵🇱🇩🇪'), 'Backspace').value).toBe('🇵🇱');
    expect(press(field('🇵🇱🇩🇪', 0), 'Delete').value).toBe('🇩🇪');
  });

  it('never leaves a lone surrogate while deleting emoji one by one', () => {
    const text = '👨‍👩‍👧‍👦👩‍💻👍🏽🇵🇱🇩🇪😀';
    const el = field(text);
    let presses = 0;
    while (el.value !== '') {
      press(el, 'Backspace');
      presses += 1;
      expect(el.value).not.toMatch(LONE_SURROGATE);
      expect(presses).toBeLessThanOrEqual(6);
    }
    expect(presses).toBe(6);
  });
});

describe('without Intl.Segmenter (code points, as in an older WebView)', () => {
  async function withoutSegmenter() {
    vi.resetModules();
    vi.stubGlobal('Intl', { ...Intl, Segmenter: undefined });
    // The `in` check of the module looks for the property, not its value.
    delete (globalThis.Intl as { Segmenter?: unknown }).Segmenter;
    try {
      return await import('./ipcDomInput');
    } finally {
      vi.unstubAllGlobals();
    }
  }

  function pressWith(
    mod: Awaited<ReturnType<typeof withoutSegmenter>>,
    el: HTMLInputElement | HTMLTextAreaElement,
    sequence: string,
  ) {
    for (const stroke of mod.parseKeySequence(sequence)) {
      mod.pressKey(stroke, shown);
    }
    return state(el);
  }

  it('still deletes a whole NFD Polish word: combining marks belong to the word', async () => {
    const mod = await withoutSegmenter();
    const el = field(POLISH_NFD);
    expect(pressWith(mod, el, 'Ctrl+Backspace').value).toBe('zażółć gęślą '.normalize('NFD'));
    const forward = field(POLISH_NFD, 0);
    expect(pressWith(mod, forward, 'Ctrl+Delete').value).toBe(' gęślą jaźń'.normalize('NFD'));
  });

  it('steps by code point and never splits a surrogate pair', async () => {
    const mod = await withoutSegmenter();
    const el = field('a😀👍🏽');
    expect(pressWith(mod, el, 'Backspace').value).toBe('a😀👍');
    expect(pressWith(mod, el, 'ArrowLeft').start).toBe(3);
    expect(pressWith(mod, el, 'Shift+ArrowLeft')).toMatchObject({ start: 1, end: 3 });
    expect(pressWith(mod, el, 'Delete').value).toBe('a👍');
    expect(el.value).not.toMatch(LONE_SURROGATE);
    expect(pressWith(mod, field('ab 𝒜𝒷'), 'Ctrl+Backspace').value).toBe('ab ');
  });
});

describe('moveCaret', () => {
  it('moves by one Polish letter and collapses with Home and End', () => {
    const el = field(POLISH);
    expect(press(el, 'ArrowLeft')).toMatchObject({ start: 16, end: 16 });
    expect(press(el, 'Left, Left')).toMatchObject({ start: 14, end: 14 });
    expect(press(el, 'ArrowRight')).toMatchObject({ start: 15, end: 15 });
    expect(press(el, 'Home')).toMatchObject({ start: 0, end: 0 });
    expect(press(el, 'ArrowLeft')).toMatchObject({ start: 0, end: 0 });
    expect(press(el, 'End')).toMatchObject({ start: 17, end: 17 });
    expect(press(el, 'ArrowRight')).toMatchObject({ start: 17, end: 17 });
  });

  it('steps over an NFD letter with its combining mark as one', () => {
    const el = field('aż'.normalize('NFD'));
    expect(el.value).toHaveLength(3);
    expect(press(el, 'ArrowLeft')).toMatchObject({ start: 1, end: 1 });
    expect(press(el, 'ArrowRight')).toMatchObject({ start: 3, end: 3 });
  });

  it('steps over surrogate pairs and emoji sequences, never inside one', () => {
    const text = 'a👨‍👩‍👧‍👦b🇵🇱c👍🏽';
    const el = field(text, 0);
    const stops: number[] = [];
    for (let i = 0; i < 8; i += 1) {
      stops.push(press(el, 'ArrowRight').start!);
    }
    const family = '👨‍👩‍👧‍👦'.length;
    expect(stops).toEqual([
      1,
      1 + family,
      2 + family,
      6 + family,
      7 + family,
      text.length,
      text.length,
      text.length,
    ]);
    const back: number[] = [];
    for (let i = 0; i < 7; i += 1) {
      back.push(press(el, 'ArrowLeft').start!);
    }
    expect(back).toEqual([7 + family, 6 + family, 2 + family, 1 + family, 1, 0, 0]);
  });

  it('extends the selection with Shift and keeps its anchor', () => {
    const el = field('abcdef', 3);
    expect(press(el, 'Shift+ArrowLeft')).toMatchObject({ start: 2, end: 3, direction: 'backward' });
    expect(press(el, 'Shift+Left')).toMatchObject({ start: 1, end: 3, direction: 'backward' });
    // Past the anchor the selection turns round.
    expect(press(el, 'Shift+Right, Shift+Right, Shift+Right')).toMatchObject({
      start: 3,
      end: 4,
      direction: 'forward',
    });
    expect(press(el, 'Shift+End')).toMatchObject({ start: 3, end: 6, direction: 'forward' });
    expect(press(el, 'Shift+Home')).toMatchObject({ start: 0, end: 3, direction: 'backward' });
  });

  it('extends a selection over a whole emoji with Shift', () => {
    const el = field('x👩‍💻');
    expect(press(el, 'Shift+ArrowLeft')).toMatchObject({ start: 1, end: 6, direction: 'backward' });
    expect(el.value.slice(el.selectionStart!, el.selectionEnd!)).toBe('👩‍💻');
  });

  it('collapses a selection to its edge without Shift', () => {
    const left = field(POLISH, 2, 9);
    expect(press(left, 'ArrowLeft')).toMatchObject({ start: 2, end: 2 });
    const right = field(POLISH, 2, 9);
    expect(press(right, 'ArrowRight')).toMatchObject({ start: 9, end: 9 });
    const home = field(POLISH, 2, 9);
    expect(press(home, 'End')).toMatchObject({ start: 17, end: 17 });
  });

  it('moves by word with Ctrl, NFC and NFD alike', () => {
    for (const text of [POLISH, POLISH_NFD]) {
      const el = field(text);
      const words = text.split(' ');
      const second = words[0]!.length + 1;
      const third = second + words[1]!.length + 1;
      expect(press(el, 'Ctrl+ArrowLeft').start).toBe(third);
      expect(press(el, 'Ctrl+Left').start).toBe(second);
      expect(press(el, 'Ctrl+Left').start).toBe(0);
      expect(press(el, 'Ctrl+Right').start).toBe(words[0]!.length);
      expect(press(el, 'Ctrl+Right').start).toBe(second + words[1]!.length);
      expect(press(el, 'Ctrl+Right').start).toBe(text.length);
    }
  });

  it('selects by word with Ctrl+Shift', () => {
    const el = field(POLISH_NFD);
    const last = 'jaźń'.normalize('NFD');
    expect(press(el, 'Ctrl+Shift+Left')).toMatchObject({
      start: POLISH_NFD.length - last.length,
      end: POLISH_NFD.length,
      direction: 'backward',
    });
  });

  it('moves within lines of a textarea and across them', () => {
    const text = 'abc\ndefgh\nij';
    const el = field(text, 7, 7, 'textarea');
    expect(press(el, 'Home')).toMatchObject({ start: 4, end: 4 });
    expect(press(el, 'End')).toMatchObject({ start: 9, end: 9 });
    expect(press(el, 'Ctrl+Home')).toMatchObject({ start: 0, end: 0 });
    expect(press(el, 'Ctrl+End')).toMatchObject({ start: 12, end: 12 });
    el.setSelectionRange(7, 7);
    expect(press(el, 'ArrowUp')).toMatchObject({ start: 3, end: 3 });
    expect(press(el, 'ArrowUp')).toMatchObject({ start: 0, end: 0 });
    el.setSelectionRange(7, 7);
    expect(press(el, 'ArrowDown')).toMatchObject({ start: 12, end: 12 });
    el.setSelectionRange(7, 7);
    expect(press(el, 'Shift+Home')).toMatchObject({ start: 4, end: 7, direction: 'backward' });
  });

  it('treats a single-line input as one line for Home and End', () => {
    const el = field('ab', 1);
    expect(press(el, 'Home').start).toBe(0);
    expect(press(el, 'End').start).toBe(2);
  });
});

describe('strokesForText', () => {
  const noShift = { ...NO_MODIFIERS };
  const shift = { ...NO_MODIFIERS, shift: true };

  it('types ASCII letters with Shift for capitals', () => {
    expect(strokesForText('aB')).toEqual([
      { key: 'a', code: 'KeyA', keyCode: 65, modifiers: noShift },
      { key: 'B', code: 'KeyB', keyCode: 66, modifiers: shift },
    ]);
  });

  it('types Polish capitals with Shift and small letters without', () => {
    const capitals = Array.from('ĄĆĘŁŃÓŚŹŻ');
    for (const [index, stroke] of strokesForText(capitals.join('')).entries()) {
      expect(stroke).toEqual({ key: capitals[index], code: '', keyCode: 0, modifiers: shift });
    }
    for (const stroke of strokesForText('ąćęłńóśźż')) {
      expect(stroke.modifiers).toEqual(noShift);
    }
  });

  it('types digits, punctuation and caseless letters without Shift', () => {
    const strokes = strokesForText('7 ,ß');
    expect(strokes.map((s) => [s.key, s.code, s.keyCode, s.modifiers.shift])).toEqual([
      ['7', 'Digit7', 55, false],
      [' ', 'Space', 32, false],
      [',', 'Comma', 188, false],
      ['ß', '', 0, false],
    ]);
  });

  it('turns CRLF, LF and a lone CR into one Enter each', () => {
    const keys = strokesForText('a\r\nb\nc\rd').map((s) => s.key);
    expect(keys).toEqual(['a', 'Enter', 'b', 'Enter', 'c', 'Enter', 'd']);
    expect(strokesForText('\r\n\r\n').map((s) => s.key)).toEqual(['Enter', 'Enter']);
    expect(strokesForText('\n')[0]).toEqual({
      key: 'Enter',
      code: 'Enter',
      keyCode: 13,
      modifiers: noShift,
    });
  });

  it('turns a tab into Tab without Shift', () => {
    expect(strokesForText('\ta')).toEqual([
      { key: 'Tab', code: 'Tab', keyCode: 9, modifiers: noShift },
      { key: 'a', code: 'KeyA', keyCode: 65, modifiers: noShift },
    ]);
  });

  it('types nothing for an empty string', () => {
    expect(strokesForText('')).toEqual([]);
  });

  it('types emoji by whole code points, never by halves of surrogate pairs', () => {
    const text = '👩‍💻👍🏽🇵🇱';
    const strokes = strokesForText(text);
    expect(strokes.map((s) => s.key).join('')).toBe(text);
    for (const stroke of strokes) {
      expect(stroke.key).not.toMatch(LONE_SURROGATE);
      expect(Array.from(stroke.key)).toHaveLength(1);
      expect(stroke.modifiers).toEqual(noShift);
    }
  });

  it('types Polish text into a field as written, NFC and NFD', () => {
    for (const text of ['Zażółć Gęślą Jaźń', 'Zażółć Gęślą Jaźń'.normalize('NFD')]) {
      const el = field('');
      for (const stroke of strokesForText(text)) {
        pressKey(stroke, shown);
      }
      expect(el.value).toBe(text);
    }
  });
});

describe('parseKeySequence', () => {
  it('reads "Ctrl+," as the comma key', () => {
    expect(parseKeySequence('Ctrl+,')).toEqual([
      { key: ',', code: 'Comma', keyCode: 188, modifiers: { ...NO_MODIFIERS, ctrl: true } },
    ]);
  });

  it('reads "Ctrl++" and a bare "+" as the plus key', () => {
    expect(parseKeySequence('Ctrl++')).toEqual([
      { key: '+', code: 'Equal', keyCode: 187, modifiers: { ...NO_MODIFIERS, ctrl: true } },
    ]);
    expect(parseKeySequence('+')).toEqual([
      { key: '+', code: 'Equal', keyCode: 187, modifiers: { ...NO_MODIFIERS } },
    ]);
  });

  it('splits a sequence on commas, but not the comma key itself', () => {
    expect(parseKeySequence('Ctrl+,, Escape').map((s) => s.key)).toEqual([',', 'Escape']);
    expect(parseKeySequence('Ctrl++, Escape').map((s) => s.key)).toEqual(['+', 'Escape']);
    expect(parseKeySequence('Shift+Tab, Return')).toEqual([
      { key: 'Tab', code: 'Tab', keyCode: 9, modifiers: { ...NO_MODIFIERS, shift: true } },
      { key: 'Enter', code: 'Enter', keyCode: 13, modifiers: { ...NO_MODIFIERS } },
    ]);
  });

  it('reads BackTab as Shift+Tab, in any case and with other modifiers', () => {
    const shiftTab = { key: 'Tab', code: 'Tab', keyCode: 9, modifiers: { ...NO_MODIFIERS, shift: true } };
    expect(parseKeySequence('BackTab')).toEqual([shiftTab]);
    expect(parseKeySequence('backtab')).toEqual([shiftTab]);
    expect(parseKeySequence('Ctrl+BACKTAB')[0]!.modifiers).toEqual({
      ...NO_MODIFIERS,
      ctrl: true,
      shift: true,
    });
  });

  it('ignores the case of modifiers and named keys', () => {
    expect(parseKeySequence('CTRL+ESC')).toEqual(parseKeySequence('Ctrl+Escape'));
    expect(parseKeySequence('ctrl+shift+pgdown')).toEqual(parseKeySequence('Control+Shift+PageDown'));
    expect(parseKeySequence('f12')[0]).toMatchObject({ key: 'F12', code: 'F12', keyCode: 123 });
  });

  it('gives a letter the case of its Shift, not of how it was written', () => {
    expect(parseKeySequence('Ctrl+K')[0]).toMatchObject({ key: 'k', code: 'KeyK', keyCode: 75 });
    expect(parseKeySequence('ctrl+k')[0]!.key).toBe('k');
    expect(parseKeySequence('Ctrl+Shift+k')[0]!.key).toBe('K');
    expect(parseKeySequence('Shift+ą')[0]).toMatchObject({ key: 'Ą', code: '', keyCode: 0 });
    expect(parseKeySequence('Ctrl+Ż')[0]!.key).toBe('ż');
  });

  it('does not care about the order of modifiers or spaces around them', () => {
    const expected = parseKeySequence('Ctrl+Shift+Alt+Meta+K');
    expect(expected[0]!.modifiers).toEqual({ ctrl: true, shift: true, alt: true, meta: true });
    expect(parseKeySequence('Meta+Alt+Shift+Ctrl+K')).toEqual(expected);
    expect(parseKeySequence(' cmd + option + shift + control + k ')).toEqual(expected);
  });

  it('reads the aliases of every modifier', () => {
    for (const [name, modifier] of [
      ['Control', 'ctrl'],
      ['Option', 'alt'],
      ['Cmd', 'meta'],
      ['Command', 'meta'],
      ['Super', 'meta'],
      ['Win', 'meta'],
    ] as const) {
      expect(parseKeySequence(`${name}+x`)[0]!.modifiers).toEqual({ ...NO_MODIFIERS, [modifier]: true });
    }
  });

  it('names what it cannot read', () => {
    expect(() => parseKeySequence('')).toThrow('The key sequence is empty');
    expect(() => parseKeySequence(' ,  ')).not.toThrow();
    expect(() => parseKeySequence('   ')).toThrow('The key sequence is empty');
    expect(() => parseKeySequence('Hyper+K')).toThrow('Unknown modifier "Hyper" in "Hyper+K"');
    expect(() => parseKeySequence('Ctrl+Foo')).toThrow('Unknown key "Foo" in "Ctrl+Foo"');
    expect(() => parseKeySequence('K+Ctrl')).toThrow('Unknown modifier "K" in "K+Ctrl"');
    expect(() => parseKeySequence('Ctrl++K')).toThrow('Unknown modifier "" in "Ctrl++K"');
    expect(() => parseKeySequence('Escape, Ctrl+Nope')).toThrow('Unknown key "Nope"');
    expect(() => parseKeySequence('Ctrl+ab')).toThrow('Unknown key "ab" in "Ctrl+ab"');
  });

  it('reads a single emoji code point as a key', () => {
    expect(parseKeySequence('😀')[0]).toMatchObject({ key: '😀', code: '', keyCode: 0 });
    expect(() => parseKeySequence('👍🏽')).toThrow('Unknown key "👍🏽"');
  });
});
