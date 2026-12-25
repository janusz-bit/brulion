import { act } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { closeOutliner, openBlock, openOutliner, press, type } from '@/test/outlinerShell';
import { flushActiveEdits, saveOpenFields } from './draftFlush';

/** A page that Android retires sends what is typed in it, whatever it waits for (`androidRetire.ts`). */

const page = vi.hoisted(() => ({ isRetired: false, retire: () => {}, over: Promise.resolve() }));
vi.mock('./androidRetire', () => ({
  isRetired: () => page.isRetired,
  sentIsSaved: (save: () => Promise<void>) => () => Promise.race([save(), page.over]),
}));

beforeEach(() => {
  page.isRetired = false;
  page.over = new Promise((resolve) => {
    page.retire = () => {
      page.isRetired = true;
      resolve();
    };
  });
});
afterEach(closeOutliner);

async function retire() {
  await act(async () => {
    page.retire();
    flushActiveEdits();
    await new Promise((resolve) => setTimeout(resolve, 5));
  });
}

it.each([
  ['after an Enter', ['Enter'], 'nowy'],
  ['after a join', ['Home', 'Backspace'], 'żółty'],
  ['after a Tab', ['Tab'], 'nowy'],
])('sends what is typed %s', async (_name, keys, text) => {
  const { shell } = await openOutliner(['ala', 'ma', 'kota']);
  openBlock(1);
  type('!');
  for (const key of keys) press(key);
  type(text);
  await retire();
  const note = (await shell.note()).join(' ');
  expect(note).toContain(text);
  expect(note.split(text)).toHaveLength(2);
});

it('sends what is typed on in the row while it is saved', async () => {
  const { shell } = await openOutliner(['ala']);
  act(() => document.querySelector<HTMLElement>('[data-testid="outliner-append-trigger"]')!.click());
  type('dr');
  act(() => void saveOpenFields());
  type('uga');
  await retire();
  expect((await shell.note()).join(' ')).toContain('druga');
});

it('sends what is typed in a row that was left', async () => {
  const { shell } = await openOutliner(['ala']);
  act(() => document.querySelector<HTMLElement>('[data-testid="outliner-append-trigger"]')!.click());
  type('raz');
  press('Enter');
  press('Tab');
  type('dwa');
  openBlock(0);
  await retire();
  expect((await shell.note()).map((line) => line.trim())).toEqual(['ala', 'raz', 'dwa']);
});

it.each([0, 1, 2, 3, 4, 5, 6, 7, 8])(
  'sends each text of a block that was left once, %i of its steps answered',
  async (answers) => {
    const { shell } = await openOutliner(['ala', 'ma', 'kota']);
    openBlock(1);
    type('!');
    for (const text of ['raz', 'dwa', 'trzy']) {
      press('Enter');
      type(text);
    }
    openBlock(0);
    for (let n = 0; n < answers; n += 1) await shell.answer();
    await retire();
    const note = (await shell.note()).join(' ');
    for (const text of ['ma!', 'raz', 'dwa', 'trzy']) expect(note.split(text), note).toHaveLength(2);
  },
);
