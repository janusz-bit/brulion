import { act, fireEvent, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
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
import { useAppStore } from '@/store/appStore';
import { unsavedTexts } from './draftFlush';

/**
 * An edit that the editor makes itself (an option of the slash menu, a suggestion, a format) and the
 * command that comes with it: the command takes the text as it is after the edit.
 */

afterEach(closeOutliner);

const listIsOpen = () => document.querySelector('[role="option"]') !== null;

/** Types `text` and takes the first suggestion with Enter. */
async function choose(text: string) {
  type(text);
  await waitFor(() => expect(listIsOpen()).toBe(true));
  // (As in a browser: what the key starts goes on before React draws what it changed.)
  await act(async () => press('Enter'));
}

/** Opens a new block below the first one. */
async function openNew(shell: OutlinerShell) {
  openBlock(0);
  press('Enter');
  await shell.settle();
  return activeField()!;
}

async function tasks(shell: OutlinerShell) {
  const { blocks } = await shell.base.call('page.read', { pageId: PAGE });
  return blocks.map((b) => `${b.isTask ? '[ ] ' : ''}${b.text}`);
}

async function leave(shell: OutlinerShell) {
  if (activeField()) fireEvent.blur(activeField()!);
  await shell.settle();
}

describe.each([true, false])('the task of the slash menu (answers late: %s)', (isLate) => {
  it.each([
    ['', 'x', '[ ] x'],
    ['kup mleko ', 'żółte', '[ ] kup mleko żółte'],
    ['', '', '[ ] '],
  ])('takes "%s/todo" without the command, and "%s" typed at once', async (before, after, line) => {
    const { shell } = await openOutliner(['raz']);
    await openNew(shell);
    type(before);
    shell.holds = () => isLate;
    await choose('/todo');
    type(after);
    // (Left empty, a block just made goes away again.)
    if (after) await leave(shell);
    else await shell.settle();
    expect(await tasks(shell)).toEqual(['raz', line]);
  });

  it('is there once another step has landed, the block left at once', async () => {
    const { shell } = await openOutliner(['raz', 'kup', 'trzy']);
    openBlock(1);
    press('Tab');
    shell.holds = () => isLate;
    await choose(' /todo');
    openBlock(2);
    await leave(shell);
    expect((await tasks(shell)).map((line) => line.trimEnd())).toEqual(['raz', '[ ] kup', 'trzy']);
  });

  it('is there with a letter typed after it, the block left at once', async () => {
    const { shell } = await openOutliner(['raz', 'trzy']);
    await openNew(shell);
    shell.holds = () => isLate;
    await choose('/todo');
    type('ż');
    openBlock(0);
    await leave(shell);
    expect(await tasks(shell)).toEqual(['raz', '[ ] ż', 'trzy']);
  });
});

it.each([
  ['a link', '[[Lek', 'żó', /^\[\[Lektury i szkice\]\]żó$/],
  ['a heading', '/h2', 'żó', /^## żó$/],
])('%s is whole when Tab and a click follow at once', async (_name, typed, after, line) => {
  const { shell } = await openOutliner(['raz', 'trzy']);
  await openNew(shell);
  await choose(typed);
  type(after);
  press('Tab');
  openBlock(0);
  await leave(shell);
  expect((await tasks(shell))[1]).toMatch(line);
});

it('a step right after a suggestion, before anything is drawn, takes it along', async () => {
  const { shell } = await openOutliner(['raz', 'trzy']);
  const field = await openNew(shell);
  type('[[Lek');
  await waitFor(() => expect(listIsOpen()).toBe(true));
  act(() => {
    fireEvent.keyDown(field, { key: 'Enter' });
    expect(shown()).toBe('[[Lektury i szkice]]|');
  });
  await leave(shell);
  expect((await tasks(shell))[1]).toBe('[[Lektury i szkice]]');
});

describe('while keys wait for a step on its way', () => {
  const selectAll = () => {
    const field = activeField()!;
    field.setSelectionRange(0, field.value.length);
    fireEvent.select(field);
  };
  const paste = (letter: string) => {
    const as: Record<string, string> = { 'text/plain': letter, 'text/html': `<b>${letter}</b>` };
    const clipboardData = { getData: (of: string) => as[of] ?? '', types: Object.keys(as), items: [], files: [] };
    if (fireEvent.paste(activeField()!, { clipboardData })) press(letter);
  };

  it('a format changes nothing: Enter may cut what is selected', async () => {
    const { shell } = await openOutliner(['raz', 'kup mleko']);
    openBlock(1, 3);
    press('Enter');
    selectAll();
    const bold = document.querySelector('[data-testid="selection-toolbar-bold"]');
    if (bold) fireEvent.click(bold);
    await leave(shell);
    expect(await tasks(shell)).toEqual(['raz', 'kup', ' mleko']);
  });

  it('the Markdown of a rich text that comes once the block is edited again is there once', async () => {
    const { shell } = await openOutliner(['raz', 'dwa', 'trzy']);
    shell.readsMarks = true;
    openBlock(1);
    press('ArrowDown', { altKey: true });
    type('!');
    paste('ż');
    press('Enter', { ctrlKey: true });
    openBlock(1);
    await act(async () => new Promise((resolve) => setTimeout(resolve, 5)));
    expect(shown()).toBe('dwa!**ż**|');
    type('ó');
    await shell.settle();
    await leave(shell);
    expect(await tasks(shell)).toEqual(['raz', 'trzy', '[ ] dwa!**ż**ó ✅ 2026-12-24']);
  });

  it('the Markdown of a rich text put in behind the caret leaves the caret where it is', async () => {
    const { shell } = await openOutliner(['raz', 'dwa', 'trzy']);
    openBlock(1);
    await act(async () => {
      paste('ż');
      press('Tab');
      press('Home');
      press('Backspace');
    });
    await leave(shell);
    expect(await tasks(shell)).toEqual(['razdwa**ż**', 'trzy']);
  });

  it('a rich text pasted into the row for a new block is there once', async () => {
    const { shell } = await openOutliner(['raz']);
    fireEvent.click(document.querySelector('[data-testid="outliner-append-trigger"]')!);
    type('dwa');
    press('Enter');
    press('ArrowUp');
    paste('ż');
    openBlock(0);
    await leave(shell);
    expect((await tasks(shell)).join(' ').split('ż')).toHaveLength(2);
  });

  it('the Markdown of a rich text pasted before the key is there once', async () => {
    const { shell } = await openOutliner(['raz', 'dwa', 'trzy']);
    openBlock(1);
    press('ArrowDown', { altKey: true });
    // (Enter comes before the answer about the paste, and the page is left after it.)
    await act(async () => {
      paste('ż');
      press('Enter');
    });
    await act(async () => new Promise((resolve) => setTimeout(resolve, 20)));
    await showPage(NEXT_PAGE);
    await leave(shell);
    expect((await tasks(shell)).join(' ').split('ż')).toHaveLength(2);
  });

  // (One of these is the moment between the refusal and the keys pressed again.)
  it.each(Array.from({ length: 16 }, (_, turns) => turns))(
    'a letter is known as not saved when its block is gone and the shell answers no more (%i)',
    async (turns) => {
      const { shell } = await openOutliner(['raz', 'dwa', 'trzy']);
      openBlock(1);
      shell.refuses = () => true;
      type('!');
      press('ArrowUp');
      shell.refuses = () => false;
      type('ż');
      press('Enter');
      await shell.elsewhere((blocks) => ({ type: 'deleteBlock', blockId: blocks[1]!.id }));
      shell.hangs = () => true;
      // The note is read again as the refusal comes: the block is gone before the keys are pressed again.
      await act(async () => {
        shell.waiting.shift()!.answer();
        for (let turn = 0; turn < turns; turn += 1) await Promise.resolve();
        const { activePage } = useAppStore.getState();
        const blocks = activePage!.blocks.filter((b) => b.text !== 'dwa');
        useAppStore.setState({ activePage: { ...activePage!, blocks } });
        await new Promise((resolve) => setTimeout(resolve, 0));
      });
      expect(unsavedTexts().join(' ')).toContain('ż');
    },
  );
});
