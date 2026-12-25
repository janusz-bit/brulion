import { act, fireEvent } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import type { EditorCommand } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import {
  activeField,
  closeOutliner,
  NEXT_PAGE,
  openBlock,
  openOutliner,
  PAGE,
  press,
  showPage,
  shown,
  type,
  type OutlinerShell,
} from '@/test/outlinerShell';
import { flushActiveEdits, saveOpenFields, unsavedTexts } from './draftFlush';

/**
 * What is typed while others change the note too, on two pages, and while the shell does not
 * answer: every text is in its block, beside it, or named.
 */

const toasts = () => useAppStore.getState().toasts.map((toast) => toast.message);
const isKeptBeside = () => toasts().some((text) => text.includes('is in a block of its own'));

afterEach(closeOutliner);

async function leave(shell: OutlinerShell) {
  if (activeField()) fireEvent.blur(activeField()!);
  await shell.settle();
}

/** Another program gives the block that reads `from` another text. */
async function writes(shell: OutlinerShell, from: string, text: string) {
  // (Once what was sent by now is in the note.)
  await act(async () => new Promise((resolve) => setTimeout(resolve, 0)));
  await shell.elsewhere((blocks) => {
    const block = blocks.find((b) => b.text === from);
    expect(block, from).toBeDefined();
    return { type: 'updateBlock', blockId: block!.id, text };
  });
}

const openRow = () =>
  fireEvent.click(document.querySelector('[data-testid="outliner-append-trigger"]')!);

describe('a change by somebody else that comes in the answer of a command of the page', () => {
  it.each([
    ['a fold', { type: 'toggleBlockFold', blockId: 'blk-0' }],
    ['a task ticked', { type: 'toggleBlockTask', blockId: 'blk-0' }],
  ] as const)('is not written over by what is typed (%s)', async (_name, command) => {
    const { shell } = await openOutliner(['ala', '  ma', 'kota']);
    openBlock(2);
    type('!');
    await writes(shell, 'kota', 'psa');
    const box = document.querySelectorAll('[data-block-id]')[0]!;
    if (command.type === 'toggleBlockFold') fireEvent.click(box.querySelector('.block-fold-btn, .fold-btn, [aria-expanded]')!);
    else act(() => void useAppStore.getState().runEditorCommand(PAGE, command as EditorCommand));
    await shell.settle();
    type('?');
    await leave(shell);
    expect(await shell.note()).toEqual(['ala', '  ma', 'psa', 'kota!?']);
    expect(isKeptBeside()).toBe(true);
  });

  it.each(['Tab', 'Alt+Up', 'Enter'])('is not written over in the block of the step (%s)', async (key) => {
    const { shell } = await openOutliner(['ala', 'ma', 'kota']);
    openBlock(1);
    type('!');
    if (key === 'Alt+Up') press('ArrowUp', { altKey: true });
    else press(key);
    // The text of the step is saved, and changed before its command comes.
    await writes(shell, 'ma!', 'cudzy');
    if (key !== 'Enter') type('?');
    await shell.settle();
    await leave(shell);
    const note = (await shell.note()).map((line) => line.trim());
    // (Cut where the caret was, and whole.)
    expect(note.join('')).toContain('cudzy');
    if (key === 'Enter') return;
    expect(note).toContain('ma!?');
    expect(isKeptBeside()).toBe(true);
  });

  it.each(['Tab', 'Backspace', 'Enter'])(
    'leaves the text kept beside it whole when %s was pressed before the answer',
    async (key) => {
      const { shell } = await openOutliner(['ala', 'ma', 'kota']);
      // (The window hears of the other text before the save that is kept beside it.)
      for (const row of [0, 2]) {
        openBlock(row);
        type('?');
      }
      openBlock(1);
      type('!');
      act(() => void flushActiveEdits());
      if (key === 'Backspace') press('Home');
      press(key);
      press('ArrowUp', { altKey: true });
      await writes(shell, 'ma', 'cudzy');
      await shell.settle();
      await leave(shell);
      const text = (await shell.note()).join(' ');
      expect(text).toContain('ma!');
      expect(text.replace(/ /g, '')).toContain('cudzy');
      expect(isKeptBeside()).toBe(true);
    },
  );

  it('takes no letter typed between a save that is kept beside and a step', async () => {
    const { shell } = await openOutliner(['ala', 'ma']);
    openBlock(1);
    press('Tab');
    press('ArrowUp');
    // The keys wait. The suggestion taken is saved, and there is nothing to join the first block to.
    type('[[Lek');
    for (const key of ['Enter', 'Home', 'Backspace', 'ż']) press(key);
    press('ArrowDown', { altKey: true });
    await writes(shell, 'ala', 'cudzy');
    await shell.settle();
    await leave(shell);
    const note = (await shell.note()).join(' ');
    for (const text of ['ż', 'cudzy', 'ala[[Lektury i szkice]]']) expect(note).toContain(text);
  });

  it('is no block of the step’s: what another program puts in between is joined as it is', async () => {
    const { shell } = await openOutliner(['ala', 'kota']);
    openBlock(1, 0);
    shell.holds = () => true;
    await shell.elsewhere(([first]) => ({ type: 'insertBlockAfter', afterBlockId: first!.id, text: 'ma' }));
    press('Backspace');
    type('ż');
    await leave(shell);
    expect(await shell.note()).toEqual(['ala', 'mażkota']);
  });

  it('that takes away the block typed into leaves the text in a block of its own', async () => {
    const { shell } = await openOutliner(['ala', 'ma', 'kota']);
    openBlock(1);
    type(' żółwia');
    await shell.elsewhere((blocks) => ({ type: 'deleteBlock', blockId: blocks[1]!.id }));
    act(() => void useAppStore.getState().runEditorCommand(PAGE, { type: 'toggleBlockTask', blockId: 'blk-2' }));
    await shell.settle();
    await leave(shell);
    expect(await shell.note()).toEqual(['ala', 'ma żółwia', 'kota']);
  });
});

describe('the row for a new block', () => {
  it('has its text saved whatever another page’s row was left with', async () => {
    const { shell } = await openOutliner(['ala'], ['beta']);
    const typeInRow = () => {
      openRow();
      type('druga');
      press('Enter');
      type('ta sama');
      press('Tab');
    };
    typeInRow();
    openBlock(0);
    await showPage(NEXT_PAGE);
    openRow();
    type('ta sama');
    act(() => void flushActiveEdits());
    await leave(shell);
    expect(await shell.note(NEXT_PAGE)).toEqual(['beta', 'ta sama']);
    expect(await shell.note()).toEqual(['ala', 'druga', '  ta sama']);
  });

  it('left with keys that wait behind the keys of a block goes to the note, and so does all after', async () => {
    const { shell } = await openOutliner(['ala', 'ma'], ['beta']);
    openBlock(0);
    press('Enter');
    type('nowy');
    press('Enter');
    openRow();
    type('druga');
    press('Enter');
    press('Tab');
    type('trzecia');
    openBlock(1);
    type('!');
    openBlock(0);
    type('?');
    await shell.answer();
    await leave(shell);
    expect(shell.waiting).toEqual([]);
    expect(unsavedTexts()).toEqual([]);
    const text = (await shell.note()).join(' ');
    for (const part of ['nowy', 'druga', 'trzecia', '!', '?']) expect(text).toContain(part);
    await showPage(NEXT_PAGE);
    openBlock(0);
    type('!');
    await leave(shell);
    expect(await shell.note(NEXT_PAGE)).toEqual(['beta!']);
  });

  it.each(['another block', 'nothing'])(
    'has what is typed after the Enter that closes it, unseen yet, left by %s',
    async (how) => {
      const { shell } = await openOutliner(['ala', 'ma']);
      openBlock(1, 0);
      press('Backspace');
      for (const key of ['ArrowDown', 'Enter']) press(key);
      type('gęś');
      if (how === 'another block') openBlock(0);
      await shell.settle();
      if (how === 'nothing') expect(shown()).toBe('gęś|');
      await leave(shell);
      expect(await shell.note()).toEqual(['alama', 'gęś']);
    },
  );

  it('that goes with its page leaves the next page its own blocks', async () => {
    const { shell } = await openOutliner(['ala', 'druga'], ['beta', 'gamma']);
    openRow();
    type('trzecia');
    await showPage(NEXT_PAGE);
    // (The row's save is answered with the blocks of the page before.)
    await shell.settle();
    openBlock(1);
    press('Enter');
    type('nowy');
    await leave(shell);
    expect(await shell.note(NEXT_PAGE)).toEqual(['beta', 'gamma', 'nowy']);
    expect(await shell.note()).toEqual(['ala', 'druga', 'trzecia']);
  });

  it('saved twice and left by Tab keeps nobody waiting for good', async () => {
    const { shell } = await openOutliner(['ala']);
    openRow();
    type('dr');
    act(() => void saveOpenFields());
    type('uga');
    act(() => void saveOpenFields());
    press('Tab');
    type('!');
    openBlock(0);
    type('?');
    await leave(shell);
    expect(await shell.note()).toEqual(['ala?', '  druga!']);
    expect(unsavedTexts()).toEqual([]);
  });
});

describe('a save that is refused again and again', () => {
  it('holds up no key that waits in the row, however often it is asked for', async () => {
    const { shell } = await openOutliner(['ala', 'ma', 'kota']);
    shell.refuses = () => true;
    for (const row of [0, 1]) {
      openBlock(row);
      type('!');
    }
    openRow();
    await shell.settle();
    type('druga');
    press('Enter');
    press('ArrowUp');
    type('?');
    // (Who waits for what is typed asks again after each step, and the refused texts are sent anew.)
    for (let n = 0; n < 12; n += 1) {
      act(() => void saveOpenFields());
      await shell.answer();
    }
    expect(shown()).toBe('kota?|');
    await shell.settle();
    shell.refuses = () => false;
    act(() => void flushActiveEdits());
    await leave(shell);
    expect(await shell.note()).toEqual(['ala!', 'ma!', 'kota?']);
    expect(toasts().join(' ')).toContain('druga');
  });
});

describe('the text of the row, refused', () => {
  it('is told when keys that wait there have gone on without it', async () => {
    const { shell } = await openOutliner(['ala']);
    shell.refuses = ({ type: kind }) => kind === 'appendBlock';
    openRow();
    type('gęś');
    act(() => void flushActiveEdits());
    press('Backspace');
    type('!');
    await shell.settle();
    expect(shown()).toBe('ala!|');
    expect(toasts().join(' ')).toContain('gęś');
    await leave(shell);
    expect(await shell.note()).toEqual(['ala!']);
  });
});

describe('a save asked for while a step is on its way, of a text the note reads another way', () => {
  it.each(
    (['Tab', 'Shift+Tab', 'Alt+Up', 'Ctrl+.'] as const).flatMap((step) =>
      (['typed on', 'a letter deleted'] as const).flatMap((edit) =>
        [0, 1, 2].map((answered) => ({ step, edit, answered })),
      ),
    ),
  )('leaves the text once: $step, $edit, after $answered answers', async ({ step, edit, answered }) => {
    const { shell } = await openOutliner(['ala', '  ma', '  x']);
    shell.readsMarks = true;
    openBlock(2);
    press('Backspace');
    type('TODO kup');
    if (step === 'Alt+Up') press('ArrowUp', { altKey: true });
    else if (step === 'Ctrl+.') press('.', { ctrlKey: true });
    else press('Tab', { shiftKey: step === 'Shift+Tab' });
    for (let n = 0; n < answered; n += 1) await shell.answer();
    if (edit === 'typed on') type(' ż');
    else press('Backspace');
    act(() => void saveOpenFields());
    if (edit === 'typed on') type('ó');
    await shell.settle();
    type('!');
    await leave(shell);
    const note = (await shell.note()).map((line) => line.trim());
    const task = edit === 'typed on' ? 'kup żó!' : 'ku!';
    expect(note.toSorted()).toEqual(['ala', 'ma', task].toSorted());
    expect(toasts()).toEqual([]);
  });
});

describe('a command that is never answered', () => {
  it('holds back nothing of another page', async () => {
    const { shell } = await openOutliner(['ala'], ['beta', 'gamma']);
    shell.hangs = (_command, pageId) => pageId.endsWith('nocny2');
    openBlock(0);
    type('!');
    press('Enter');
    type('kot');
    await showPage(NEXT_PAGE);
    openBlock(0);
    type(' żółw');
    press('Enter');
    await shell.settle();
    type('nowy');
    await leave(shell);
    expect(await shell.note(NEXT_PAGE)).toEqual(['beta żółw', 'nowy', 'gamma']);
  });

  it('leaves the text named that a step was saving when its block was left', async () => {
    const { shell, unmount } = await openOutliner(['ala', 'ma']);
    shell.hangs = () => true;
    openBlock(0);
    type(' żółw');
    press('Enter');
    type('gęś');
    unmount();
    expect(unsavedTexts()).toEqual(['ala żółwgęś']);
  });

  it('leaves what is typed after it named, the view closed or not', async () => {
    const { shell, unmount } = await openOutliner(['ala', 'ma']);
    shell.hangs = () => true;
    openBlock(0);
    type('!');
    openBlock(1);
    type(' kota');
    expect(unsavedTexts().join(' ')).toContain('ma kota');
    openBlock(0);
    expect(unsavedTexts().join(' ')).toContain('ma kota');
    unmount();
    expect(unsavedTexts().join(' ')).toContain('ma kota');
    expect(flushActiveEdits().length).toBeGreaterThan(0);
  });
});

describe('a word the keyboard corrects while Enter is on its way', () => {
  it.each([
    ['teh', 'the'],
    ['zolw', 'żółw'],
    ['dont', 'don’t'],
  ])('is corrected in the block it is in (%s)', async (word, corrected) => {
    for (const answered of [0, 1]) {
      const { shell } = await openOutliner(['ala', 'x']);
      openBlock(0);
      type(` ${word}`);
      press('Enter');
      const field = activeField()!;
      for (let n = 0; n < answered; n += 1) await shell.answer();
      if (activeField() === field) {
        const value = `ala ${corrected}`;
        fireEvent.change(field, { target: { value, selectionStart: value.length } });
      }
      type('nowy');
      await shell.settle();
      expect(shown()).toBe('nowy|');
      await leave(shell);
      expect(await shell.note()).toEqual([`ala ${corrected}`, 'nowy', 'x']);
      closeOutliner();
    }
  });

  it('is corrected before the cut when Enter cuts the text', async () => {
    const { shell } = await openOutliner(['ala kota']);
    openBlock(0, 3);
    type(' teh');
    press('Enter');
    const value = 'ala the kota';
    fireEvent.change(activeField()!, { target: { value, selectionStart: 7, selectionEnd: 7 } });
    type('x');
    await leave(shell);
    expect((await shell.note()).map((line) => line.trim())).toEqual(['ala the', 'x kota']);
  });
});

describe('a text typed after a refused save into a block that the keys of a left one join', () => {
  it('is made from what the note has', async () => {
    const { shell } = await openOutliner(['ala', 'ma', 'kota', 'inny']);
    openBlock(2);
    for (const key of ['Home', 'Backspace', 'Home', 'Backspace']) press(key);
    openBlock(1);
    type(' żółtego');
    let left = 1;
    shell.refuses = ({ type: kind }) => kind === 'updateBlock' && left-- > 0;
    act(() => void saveOpenFields());
    type('!');
    await shell.settle();
    await leave(shell);
    const note = await shell.note();
    expect(note.join(' ')).toContain('ma żółtego!');
    expect(note.join(' ').match(/żółtego/g)).toHaveLength(1);
    expect(isKeptBeside()).toBe(false);
  });
});
