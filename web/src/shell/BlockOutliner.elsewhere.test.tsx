import { act, fireEvent } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { RpcCallError, type EditorCommand, type RpcTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import {
  activeField,
  closeOutliner,
  compose,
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
import {
  FLUSH_ACTIVE_EDIT_EVENT,
  flushActiveEdits,
  saveOpenFields,
  unsavedTexts,
} from './draftFlush';
import type { MobileBlockTarget } from './mobileBlockTarget';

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

  it('is shown when nothing was typed over it, and typed on', async () => {
    const { shell } = await openOutliner(['ala', 'ma']);
    openBlock(1);
    type('!');
    press('Tab');
    await writes(shell, 'ma!', 'cudzy');
    press('ArrowUp', { altKey: true });
    await shell.settle();
    expect(shown()).toBe('cudzy|');
    type('?');
    await leave(shell);
    expect((await shell.note()).map((line) => line.trim())).toContain('cudzy?');
    expect(toasts()).toEqual([]);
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

  it('leaves the text typed on in the editor that is refused after a save kept beside', async () => {
    const { shell } = await openOutliner(['ala', 'ma']);
    openBlock(1);
    type('!');
    await writes(shell, 'ma', 'cudzy');
    act(() => void flushActiveEdits());
    type('ż');
    openBlock(0);
    shell.refuses = () => true;
    await shell.settle();
    expect(unsavedTexts()).toEqual(['ma!ż']);
    shell.refuses = () => false;
    act(() => void flushActiveEdits());
    await leave(shell);
    expect(await shell.note()).toEqual(['ala', 'cudzy', 'ma!ż']);
  });

  it('into the block of the row is told when the row makes a new one', async () => {
    const { shell } = await openOutliner(['ala']);
    openRow();
    type('gęś');
    act(() => void saveOpenFields());
    await shell.settle();
    await writes(shell, 'gęś', 'gęś cudza');
    press('Tab');
    await leave(shell);
    expect(await shell.note()).toEqual(['ala', 'gęś cudza', '  gęś']);
    expect(isKeptBeside()).toBe(true);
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
    const { shell, unmount } = await openOutliner(['ala'], ['beta']);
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
    // (No blur tells that the row is left.)
    unmount();
    await shell.settle();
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

  it('is not the block above it when it was saved, and left with the keys that go up', async () => {
    const { shell, unmount } = await openOutliner(['ala']);
    openRow();
    type('dr');
    act(() => void saveOpenFields());
    type('uga');
    for (const key of ['Tab', 'ArrowUp', '!']) press(key);
    unmount();
    await shell.settle();
    expect(await shell.note()).toEqual(['ala!', '  druga']);
    expect(toasts()).toEqual([]);
  });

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

describe('a word composed in the row while keys wait', () => {
  it.each([
    [['Tab', '(', 'b'], ['ala', 'raz', '  xyzb']],
    [['Tab', 'a', '('], ['ala', 'raz', '  axyz']],
    [['Backspace', '('], ['ala', 'razxyz']],
    [['ArrowUp', '('], ['ala', 'razxyz']],
  ])('is where the keys before it left the caret (%s)', async (keys, note) => {
    for (const how of ['answered', 'left']) {
      const { shell } = await openOutliner(['ala']);
      openRow();
      type('raz');
      press('Enter');
      for (const key of keys) {
        if (key !== '(') press(key);
        else {
          compose('xyz');
          fireEvent.compositionEnd(activeField()!, { data: 'xyz' });
        }
      }
      if (how === 'left') openBlock(0);
      await leave(shell);
      expect(await shell.note(), how).toEqual(note);
      closeOutliner();
    }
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

  it('leaves the text named whose first save was refused', async () => {
    const { shell, unmount } = await openOutliner(['ala', 'ma']);
    openBlock(0);
    type(' żółw');
    shell.refuses = () => true;
    act(() => void saveOpenFields());
    press('Enter');
    type('gęś');
    await turn();
    shell.hangs = () => true;
    await shell.answer();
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

describe('a click while keys wait', () => {
  /** Puts the caret at `at` in the field, as a click does. */
  const clickAt = (at: number) => {
    activeField()!.setSelectionRange(at, at);
    fireEvent.click(activeField()!);
  };

  it.each([
    ['before what is typed', ['click', 'Z'], '  kZota'],
    ['after a letter', ['1', 'click', 'Z'], '  kZota1'],
    ['alone', ['click', 'answers', 'Z'], '  kZota'],
    ['before a composition', ['click', 'compose'], '  kZota'],
    ['after a composition', ['compose', 'click', '1'], '  k1otaZ'],
  ])('puts the caret there: %s', async (_name, order, line) => {
    const { shell } = await openOutliner(['ala', 'kota']);
    openBlock(1);
    press('Tab');
    press('Tab');
    for (const step of order) {
      if (step === 'click') clickAt(1);
      else if (step === 'answers') await shell.settle();
      else if (step === 'compose') {
        compose('Z');
        fireEvent.compositionEnd(activeField()!, { data: 'Z' });
      } else type(step);
    }
    await leave(shell);
    expect(await shell.note()).toEqual(['ala', line]);
  });
});

// (One of these is the moment between the answer and the keys pressed again.)
it.each([0, 1, 2, 3, 4, 5, 6, 7])(
  'a step that lands as another page is shown leaves what is typed behind it once (%i)',
  async (turns) => {
    const { shell } = await openOutliner(['ala', 'ma'], ['beta']);
    openBlock(0);
    type('!');
    // (Nothing is above to join to: the step lands without asking the shell.)
    for (const key of ['Home', 'Backspace', 'ż', 'Home', 'Backspace', 'ó']) press(key);
    await act(async () => {
      for (let turn = 0; turn < turns; turn += 1) await Promise.resolve();
      await useAppStore.getState().openPage(NEXT_PAGE);
    });
    await leave(shell);
    expect(await shell.note()).toEqual(['óżala!', 'ma']);
    expect(isKeptBeside()).toBe(false);
  },
);

it('keys that wait are pressed where the caret was in a text that somebody else changed', async () => {
  const { shell } = await openOutliner(['ala', 'ma']);
  fireEvent.select(openBlock(1));
  await writes(shell, 'ma', 'mają');
  // (The step's own answer brings the change.)
  press('Tab');
  press('Home');
  press('Backspace');
  type('ż');
  // (A browser that draws the field's text again puts the caret at its end.)
  const field = activeField()!;
  field.setSelectionRange(2, 2);
  fireEvent.select(field);
  await shell.settle();
  await leave(shell);
  expect(await shell.note()).toEqual(['alażmają']);
});

it('a row whose text was refused has it before the next letter', async () => {
  const { shell } = await openOutliner(['ala']);
  openRow();
  type('dwa');
  shell.refuses = () => true;
  act(() => void flushActiveEdits());
  shell.refuses = () => false;
  await act(async () => {
    shell.waiting.shift()!.answer();
    // (As soon as the refusal is known, and before React's next turn.)
    for (let turn = 0; turn < 40; turn += 1) await Promise.resolve();
    expect(activeField()!.value).toBe('dwa');
  });
  type('ż');
  await leave(shell);
  expect((await shell.note()).join(' ')).toContain('dwa');
});

describe('a block left with an opening line of code alone', () => {
  /** Three paragraphs: code of a list item ends with that. */
  const openParagraphs = async () => {
    const opened = await openOutliner([], ['beta']);
    opened.shell.holds = () => false;
    await showPage(NEXT_PAGE);
    await opened.shell.base.call('page.write', { pageId: PAGE, content: 'ala\n\nx\n\nkota\n' });
    await showPage(PAGE);
    opened.shell.holds = () => true;
    return opened;
  };

  it.each([
    ['```js', 'a click', '```js\n```'],
    ['~~~~ ż', 'an arrow', '~~~~ ż\n~~~~'],
    ['```', 'another page', '```\n```'],
    ['```js', 'Home before the click', '```js\n```'],
    ['```js', 'a click while a step is on its way', '```js\n```'],
    ['a ```js', 'a click', 'a ```js'],
  ])('gets the closing one ("%s", left by %s)', async (typed, how, text) => {
    const { shell } = await openParagraphs();
    openBlock(1);
    press('Backspace');
    if (how.endsWith('on its way')) press('ArrowUp', { altKey: true });
    if (how.endsWith('on its way')) press('ArrowDown', { altKey: true });
    type(typed);
    if (how.startsWith('Home')) act(() => void saveOpenFields());
    if (how === 'an arrow') press('ArrowDown');
    else if (how === 'another page') await showPage(NEXT_PAGE);
    else openBlock(2);
    await shell.settle();
    expect(await shell.note()).toEqual(['ala', text, 'kota']);
    expect(isKeptBeside()).toBe(false);
    // One undo takes the closing line out again.
    if (text === typed) return;
    await showPage(PAGE);
    act(() => void useAppStore.getState().runEditorCommand(PAGE, { type: 'undo' }));
    await shell.settle();
    expect(await shell.note()).toEqual(['ala', typed, 'kota']);
  });

  it('gets none from a change that no person made here, nor a second one', async () => {
    const { shell } = await openParagraphs();
    openBlock(0);
    await writes(shell, 'x', '```py');
    const { id: blockId } = useAppStore.getState().activePage!.blocks[0]!;
    act(() => void useAppStore.getState().runEditorCommand(PAGE, { type: 'toggleBlockFold', blockId }));
    await shell.settle();
    openBlock(2);
    await shell.settle();
    expect(await shell.note()).toEqual(['ala', '```py', 'kota']);
    openBlock(1);
    await writes(shell, '```py', '```py\n```');
    openBlock(2);
    await shell.settle();
    expect(await shell.note()).toEqual(['ala', '```py\n```', 'kota']);
  });

  it('gets none in a list, whose item ends it', async () => {
    const { shell } = await openOutliner(['ala', 'x', 'kota']);
    openBlock(1);
    press('Backspace');
    type('```js');
    openBlock(2);
    await shell.settle();
    expect(await shell.note()).toEqual(['ala', '```js', 'kota']);
  });

  it('gets none while it is edited, and one as the last block too', async () => {
    const { shell } = await openParagraphs();
    openBlock(1);
    press('Backspace');
    type('```js');
    act(() => void saveOpenFields());
    await shell.settle();
    expect(await shell.note()).toEqual(['ala', '```js', 'kota']);
    openBlock(2);
    openBlock(1);
    type('x');
    await shell.settle();
    await leave(shell);
    expect(await shell.note()).toEqual(['ala', '```jsx\n```', 'kota']);
    openBlock(2);
    for (let i = 0; i < 4; i += 1) press('Backspace');
    type('```');
    await leave(shell);
    expect(await shell.note()).toEqual(['ala', '```jsx\n```', '```\n```']);
  });
});

it('a text sent with a Tab is known as not saved when the shell answers no more', async () => {
  const { shell, unmount } = await openOutliner(['ala', 'ma']);
  openBlock(1);
  type('ż');
  shell.refuses = () => true;
  shell.hangs = () => true;
  press('Tab');
  fireEvent.blur(activeField()!);
  openRow();
  unmount();
  await act(async () => new Promise((resolve) => setTimeout(resolve, 5)));
  expect(unsavedTexts().join(' ')).toContain('maż');
});

describe('a word the keyboard corrects while Enter is on its way', () => {
  it.each([
    ['typed on', '?', false],
    ['left at once', '?', true],
    ['', '', false],
  ])('is corrected in the text the shell refused, %s', async (_name, more, isLeft) => {
    const { shell } = await openOutliner(['raz', 'x', 'trzy']);
    openBlock(1);
    type(' teh');
    shell.refuses = () => true;
    press('ArrowUp');
    fireEvent.change(activeField()!, { target: { value: 'x the', selectionStart: 5 } });
    type(more);
    if (isLeft) openBlock(2);
    shell.refuses = () => false;
    await shell.answer();
    await leave(shell);
    expect(await shell.note()).toEqual(['raz', `x the${more}`, 'trzy']);
    expect(isKeptBeside()).toBe(false);
  });

  it.each([
    ['', 'TODO kup teh', 'TODO kup the', ['raz', 'kup the', 'nowy', 'trzy']],
    ['zeta', 'TODO kup teh ', 'TODO kup the ', ['raz', 'kup the ', 'nowyzeta', 'trzy']],
  ])('is corrected in a task typed with its mark (before "%s")', async (rest, typed, to, note) => {
    const { shell } = await openOutliner(['raz', rest || 'y', 'trzy']);
    shell.readsMarks = true;
    openBlock(1, 0);
    if (!rest) press('Delete');
    type(typed);
    press('Enter');
    fireEvent.change(activeField()!, {
      target: { value: `${to}${rest}`, selectionStart: to.length, selectionEnd: to.length },
    });
    type('nowy');
    await leave(shell);
    expect(await shell.note()).toEqual(note);
    expect(isKeptBeside()).toBe(false);
  });

  it('three times in two words, is as each was corrected last', async () => {
    const { shell } = await openOutliner(['x']);
    openBlock(0);
    type(' teh dont');
    press('Enter');
    for (const value of ['x the dont', 'x teh don’t', 'x thé dont']) {
      fireEvent.change(activeField()!, { target: { value, selectionStart: value.length } });
    }
    await leave(shell);
    expect((await shell.note())[0]).toBe('x thé don’t');
  });

  it('and another word, has both corrected', async () => {
    const { shell } = await openOutliner(['x']);
    openBlock(0);
    type(' teh cta');
    press('Enter');
    for (const value of ['x the cta', 'x teh cat']) {
      fireEvent.change(activeField()!, { target: { value, selectionStart: value.length } });
      expect(unsavedTexts().join()).toContain(value === 'x the cta' ? value : 'x the cat');
    }
    type('nowy');
    await leave(shell);
    expect(await shell.note()).toEqual(['x the cat', 'nowy']);
  });

  it('twice, is as it was corrected last', async () => {
    const { shell } = await openOutliner(['ala', 'x']);
    openBlock(0);
    type(' teh');
    press('Enter');
    for (const value of ['ala the', 'ala thee']) {
      fireEvent.change(activeField()!, { target: { value, selectionStart: value.length } });
    }
    type('nowy');
    await leave(shell);
    expect(await shell.note()).toEqual(['ala thee', 'nowy', 'x']);
    expect(toasts()).toEqual([]);
  });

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

/** What was sent by now is carried out, and its answers wait. */
const turn = () => act(async () => new Promise((resolve) => setTimeout(resolve, 0)));

describe('a composition while keys wait', () => {
  it.each([
    ['Home', 'before', saveOpenFields],
    ['Home', 'after', saveOpenFields],
    ['a quit', 'before', flushActiveEdits],
    ['a quit', 'after', flushActiveEdits],
  ])('is asked for once by %s %s the answer', async (_name, when, ask) => {
    const { shell } = await openOutliner(['ala', 'ma']);
    let asked = 0;
    const count = (event: Event) => {
      asked += 1;
      // (Or a circle would hold the test for good.)
      if (asked > 50) event.stopImmediatePropagation();
    };
    window.addEventListener(FLUSH_ACTIVE_EDIT_EVENT, count, true);
    openBlock(0);
    press('Enter');
    await turn();
    if (when === 'before') act(() => void ask());
    compose('zół');
    await shell.answer();
    if (when === 'after') act(() => void ask());
    await turn();
    window.removeEventListener(FLUSH_ACTIVE_EDIT_EVENT, count, true);
    expect(asked).toBeLessThan(4);
    expect(unsavedTexts().join(' ')).toContain('zół');
    fireEvent.compositionEnd(activeField()!, { data: 'zół' });
    await leave(shell);
    expect(await shell.note()).toEqual(['ala', 'zół', 'ma']);
  });

  it.each([
    [['Tab', 'Tab'], 2, ['ala', '  koZta']],
    [['Tab', 'Backspace'], 0, ['alaZkota']],
    [['Tab', 'Enter'], 2, ['ala', '  ko', '  Zta']],
  ])('is where the caret was (%s)', async (keys, at, note) => {
    for (const ends of ['before', 'after']) {
      const { shell } = await openOutliner(['ala', 'kota']);
      const field = openBlock(1, at);
      for (const key of keys) press(key);
      compose('Z');
      const end = () => fireEvent.compositionEnd(field, { data: 'Z' });
      if (ends === 'before') end();
      await shell.settle();
      if (ends === 'after') end();
      await shell.settle();
      await leave(shell);
      expect(await shell.note(), ends).toEqual(note);
      closeOutliner();
    }
  });

  it('is in the note when its view is closed', async () => {
    const { shell, unmount } = await openOutliner(['ala', 'ma']);
    openBlock(0);
    press('Enter');
    compose('zół');
    unmount();
    await shell.settle();
    expect(await shell.note()).toEqual(['ala', 'zół', 'ma']);
  });
});

describe('what the page’s own commands did before', () => {
  it('is over for a block that an undo made again', async () => {
    const { shell } = await openOutliner(['ala', 'l', 'kota']);
    openBlock(1, 0);
    press('Backspace');
    openBlock(2);
    await shell.settle();
    press('z', { ctrlKey: true });
    await shell.settle();
    openBlock(1);
    type('ek');
    await shell.elsewhere((blocks) => ({ type: 'deleteBlock', blockId: blocks[1]!.id }));
    await showPage(PAGE);
    await leave(shell);
    expect(await shell.note()).toEqual(['ala', 'lek', 'kota']);
  });

  it('is over for a block that an undo elsewhere brought back', async () => {
    const { shell } = await openOutliner(['ala', 'ma', 'kota']);
    openBlock(1, 0);
    press('Backspace');
    await leave(shell);
    // (The button of the page: no command of the outliner.)
    act(() => void useAppStore.getState().runEditorCommand(PAGE, { type: 'undo' }));
    await shell.settle();
    openBlock(1);
    type(' żółwia');
    await shell.elsewhere((blocks) => ({ type: 'deleteBlock', blockId: blocks[1]!.id }));
    await showPage(PAGE);
    await leave(shell);
    expect(await shell.note()).toEqual(['ala', 'ma żółwia', 'kota']);
  });

  it('is over for a block that shows what somebody else made of it since', async () => {
    const { shell } = await openOutliner(['ala', 'ma', 'kota', 'psa']);
    openBlock(1);
    type('X');
    openBlock(2);
    await shell.settle();
    await writes(shell, 'maX', 'ma');
    type('!');
    openBlock(3);
    await shell.settle();
    openBlock(1);
    type('?');
    await leave(shell);
    expect(await shell.note()).toEqual(['ala', 'ma?', 'kota!', 'psa']);
    expect(toasts()).toEqual([]);
  });
});

describe('texts that wait for their turn', () => {
  it.each([
    ['in its view', []],
    ['after its view was closed', ['close', 'rename', 'open']],
    ['before its view is closed', ['rename', 'close', 'open']],
    ['before another page is shown', ['rename', 'next']],
    ['once another page is shown', ['next', 'rename']],
  ])('go to the page under its new name, given %s', async (_name, order) => {
    const { shell, unmount, again } = await openOutliner(['ala', 'ma', 'kota'], ['beta']);
    const real = shell.base.call.bind(shell.base) as (...call: unknown[]) => Promise<never>;
    let isRenamed = false;
    shell.base.call = (async (method: string, params: { pageId?: string }) => {
      if (params.pageId === PAGE && isRenamed) throw new RpcCallError('Page not found', 'not_found');
      if (params.pageId === 'nowa') return real(method, { ...params, pageId: PAGE });
      return real(method, params);
    }) as RpcTransport['call'];
    for (const [row, letter] of [...'!?+'].entries()) {
      openBlock(row);
      type(letter);
    }
    await turn();
    const rename = () => {
      isRenamed = true;
      shell.renamed(PAGE, 'nowa');
      const { activePage } = useAppStore.getState();
      const isShown = activePage?.id === PAGE;
      useAppStore.setState({
        lastPageRename: { from: PAGE, to: 'nowa' },
        ...(isShown ? { activePageId: 'nowa', activePage: { ...activePage, id: 'nowa' } } : {}),
      });
    };
    for (const step of order.length > 0 ? order : ['rename']) {
      if (step === 'rename') act(rename);
      else if (step === 'close') unmount();
      else if (step === 'open') again();
      else await showPage(NEXT_PAGE);
    }
    await leave(shell);
    expect(await shell.note('nowa')).toEqual(['ala!', 'ma?', 'kota+']);
    expect(toasts()).toEqual([]);
  });

  it('are what the view opened next goes on from', async () => {
    const { shell, unmount, again } = await openOutliner(['ala', 'ma', 'kota']);
    openBlock(0);
    type('!');
    openBlock(1);
    type('?');
    unmount();
    again();
    openBlock(1);
    type('Z');
    await leave(shell);
    expect((await shell.note())[0]).toBe('ala!');
    expect(Array.from((await shell.note())[1]!).toSorted()).toEqual(Array.from('?Zam'));
    expect(await shell.note()).toHaveLength(3);
    expect(toasts()).toEqual([]);
  });

  it('are made over a join that came before them, the page opened again since', async () => {
    const { shell } = await openOutliner(['ala', 'ma', 'kota'], ['beta']);
    openBlock(2, 0);
    press('Backspace');
    type('7');
    openBlock(1);
    type('!');
    await showPage(NEXT_PAGE);
    await shell.answer();
    await showPage(PAGE);
    await leave(shell);
    expect(toasts()).toEqual([]);
    const note = await shell.note();
    expect(note).toHaveLength(2);
    expect(Array.from(note[1]!).toSorted()).toEqual(Array.from('ma!7kota').toSorted());
  });

  it('are not written over by the list button of the keyboard bar', async () => {
    const { shell } = await openOutliner(['ala', 'ma', 'kota']);
    // (The button reads the lines of the note.)
    const real = shell.base.call.bind(shell.base) as (...call: unknown[]) => Promise<{ blocks: object[] }>;
    shell.base.call = (async (method: string, params: unknown) => {
      const answer = await real(method, params);
      if (method !== 'editor.command') return answer;
      return { ...answer, blocks: answer.blocks.map((b, line) => ({ ...b, line, kind: 'listItem' })) };
    }) as RpcTransport['call'];
    openBlock(1);
    let target: MobileBlockTarget | undefined;
    const detail = { provide: (given: MobileBlockTarget) => (target = given) };
    const ask = new CustomEvent('brulion:mobile-block-target', { bubbles: true, detail });
    act(() => void activeField()!.dispatchEvent(ask));
    act(() => void target!.cycleList('ma'));
    await turn();
    openBlock(2);
    type(' żółw');
    openBlock(0);
    await leave(shell);
    expect(shell.commands.map(({ type: kind }) => kind)).toContain('replaceSource');
    expect((await shell.note()).join(' ')).toContain('kota żółw');
  });

  it('are known as saved when a step saved more than its key was pressed with', async () => {
    const { shell } = await openOutliner(['ala', 'ma']);
    openBlock(0);
    type('!');
    openBlock(1);
    type('34');
    press('Tab');
    type('5');
    await shell.settle();
    expect(unsavedTexts()).toEqual([]);
    expect(await shell.note()).toEqual(['ala!', '  ma345']);
  });
});

describe('a block edited again while the keys it was left with are carried out', () => {
  it.each([
    ['composed', '!', ['ala', 'ma!', 'x', 'kota']],
    ['corrected', 'mą', ['ala', 'mą', 'x', 'kota']],
  ])('has what is %s there', async (how, text, note) => {
    const { shell } = await openOutliner(['ala', 'ma', 'kota']);
    openBlock(1);
    press('Enter');
    type('x');
    openBlock(0);
    const field = openBlock(1);
    if (how === 'composed') {
      type(text);
      compose('?');
      fireEvent.compositionEnd(field, { data: '?' });
      press('Backspace');
    } else fireEvent.change(field, { target: { value: text, selectionStart: 2, selectionEnd: 2 } });
    openBlock(0);
    await leave(shell);
    expect(await shell.note()).toEqual(note);
    expect(toasts()).toEqual([]);
  });
});

it('a composition whose block is joined to another before its end is in that one', async () => {
  const { shell } = await openOutliner(['ala', 'ma', 'kota']);
  openBlock(1, 0);
  press('Backspace');
  press('ArrowUp');
  openBlock(2);
  openBlock(1);
  press('End');
  compose('ż');
  await leave(shell);
  expect(await shell.note()).toEqual(['alamaż', 'kota']);
});

it('a composition is kept when somebody else changed the block that a join takes meanwhile', async () => {
  const { shell } = await openOutliner(['ala', 'ma', 'kota']);
  await writes(shell, 'kota', 'cudzy');
  openBlock(1);
  type('12');
  openBlock(2, 0);
  press('Backspace');
  press('Backspace');
  const field = activeField()!;
  compose('Z');
  await shell.settle();
  fireEvent.compositionEnd(field, { data: 'Z' });
  await leave(shell);
  expect(await shell.note()).toEqual(['ala', 'ma1Zcudzy']);
});

it('a composition whose field goes with the join before it is in the joined block', async () => {
  const { shell } = await openOutliner(['ala', 'ma', 'kota', 'psa']);
  // The keys of the last block, left, join it to the one above, which is edited by then.
  openBlock(1);
  type('1');
  openBlock(2);
  type('2');
  press('Home');
  press('Backspace');
  openBlock(3);
  openBlock(2);
  press('Tab');
  press('End');
  compose('Y');
  fireEvent.compositionEnd(activeField()!, { data: 'Y' });
  compose('Z');
  await shell.settle();
  await leave(shell);
  expect(await shell.note()).toEqual(['ala', '  ma1kota2YZ', 'psa']);
});

it('Enter in code is a line break in it, with what is typed right after', async () => {
  const { shell } = await openOutliner(['x', 'dalej']);
  openBlock(0);
  press('Backspace');
  type('```js');
  press('Enter');
  type('let ż;');
  press('Enter');
  type('b');
  await shell.settle();
  expect(shown()).toBe('```js\nlet ż;\nb|\n```');
  await leave(shell);
  expect(await shell.note()).toEqual(['```js\nlet ż;\nb\n```', 'dalej']);
});
