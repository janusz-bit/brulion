import { fireEvent } from '@testing-library/react';
import { afterEach, expect, it } from 'vitest';
import { activeField, closeOutliner, openBlock, openOutliner, press } from '@/test/outlinerShell';

/**
 * Random keys that select and move the caret by words, and pastes, between those that ask the shell:
 * pressed at once they leave the note that they leave when each waits for the one before it. More of
 * them, once: `WALKS=500 WALK_FROM=0 npx vitest run …`. (No arrows up and down: in a text of several
 * lines the browser moves the caret by itself, which nothing does here.)
 */

afterEach(closeOutliner);

const KEYS =
  'z ż ó Enter Tab Shift+Tab Shift+Enter Backspace Home End ArrowLeft ArrowRight Ctrl+a paste Shift+ArrowLeft Shift+ArrowRight Shift+Home Shift+End Ctrl+Home Ctrl+ArrowLeft Ctrl+ArrowRight'.split(
    ' ',
  );

/** Numbers that look random and are the same for the same seed. */
function randomOf(seed: number) {
  let a = seed * 2654435761;
  return (below: number) => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return (((t ^ (t >>> 14)) >>> 0) / 4294967296) * below | 0;
  };
}

const wordBefore = (text: string, at: number) => at - /[\p{L}\p{N}]*[^\p{L}\p{N}]*$/u.exec(text.slice(0, at))![0].length;
const wordAfter = (text: string, at: number) => at + /^[^\p{L}\p{N}]*[\p{L}\p{N}]*/u.exec(text.slice(at))![0].length;

/** Where the browser takes the caret with the key, by itself. */
function placeOf(name: string, isCtrl: boolean, text: string, at: number): number {
  const lineEnd = text.indexOf('\n', at);
  if (name === 'Home') return isCtrl || at === 0 ? 0 : text.lastIndexOf('\n', at - 1) + 1;
  if (name === 'End') return lineEnd < 0 ? text.length : lineEnd;
  if (name === 'ArrowLeft') return isCtrl ? wordBefore(text, at) : Math.max(0, at - 1);
  return isCtrl ? wordAfter(text, at) : Math.min(text.length, at + 1);
}

/** Presses the key and does what the browser does with it, unless the editor took it. */
function hit(key: string) {
  const field = activeField();
  const name = key.split('+').at(-1)!;
  const [ctrlKey, shiftKey] = [key.startsWith('Ctrl'), key.startsWith('Shift')];
  const isPlainKey = !/Home|End/.test(name) && !ctrlKey && !shiftKey;
  if (key !== 'paste' && (isPlainKey || name === 'Tab')) {
    press(name, { shiftKey });
    if (activeField()) fireEvent.select(activeField()!);
    return;
  }
  const isBrowsers = key === 'paste' || fireEvent.keyDown(field ?? document.body, { key: name, ctrlKey, shiftKey });
  if (!isBrowsers || !field || activeField() !== field) return;
  const { value, selectionStart: start, selectionEnd: end, selectionDirection } = field;
  if (key === 'paste' || name === 'Enter') {
    const text = key === 'paste' ? 'PQ' : '\n';
    const caret = start + text.length;
    fireEvent.change(field, {
      target: { value: value.slice(0, start) + text + value.slice(end), selectionStart: caret, selectionEnd: caret },
    });
    return;
  }
  const [fixed, moving] = selectionDirection === 'backward' ? [end, start] : [start, end];
  const at = placeOf(name, ctrlKey, value, !shiftKey && name === 'Home' ? start : moving);
  if (name === 'a') field.setSelectionRange(0, value.length);
  else if (!shiftKey) field.setSelectionRange(at, at);
  else field.setSelectionRange(Math.min(fixed, at), Math.max(fixed, at), at < fixed ? 'backward' : 'forward');
  fireEvent.select(field);
}

/**
 * The note after the keys, each pressed once the one before it is done, or as soon as it can be.
 * `null`: Ctrl+A selected the blocks themselves, and what the keys do then is not about their text.
 */
async function noteAfter(keys: string[], waits: boolean, random: (below: number) => number) {
  const { shell } = await openOutliner(['ala ma', 'kota pies', 'psy']);
  openBlock(1);
  for (const key of keys) {
    hit(key);
    if (waits) {
      await shell.settle();
      if (!activeField()) {
        closeOutliner();
        return null;
      }
    } else if (random(4) === 0 && shell.waiting.length > 0) await shell.answer();
  }
  await shell.settle();
  if (activeField()) fireEvent.blur(activeField()!);
  await shell.settle();
  const note = await shell.note();
  closeOutliner();
  return note;
}

const WALKS = Number(process.env.WALKS ?? 20);
const FROM = Number(process.env.WALK_FROM ?? 0);

it('leave the note that they leave one at a time', async () => {
  for (let seed = FROM; seed < FROM + WALKS; seed += 1) {
    const random = randomOf(seed);
    const keys = Array.from({ length: 10 }, () => KEYS[random(KEYS.length)]!);
    const waited = await noteAfter(keys, true, random);
    if (!waited) continue;
    expect(await noteAfter(keys, false, random), `seed ${seed}: ${keys.join(' ')}`).toEqual(waited);
  }
}, 600_000);
