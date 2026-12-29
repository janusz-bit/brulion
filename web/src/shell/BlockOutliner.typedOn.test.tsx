import { act, fireEvent } from '@testing-library/react';
import { afterEach, describe, expect, it, onTestFinished } from 'vitest';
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
} from '@/test/outlinerShell';
import { flushActiveEdits, saveOpenFields, unsavedTexts } from './draftFlush';

/**
 * What is typed while the shell carries out an Enter, a Tab, a join or an undo is in the note, once
 * and in its place, as if each key had waited for the one before it.
 */

const state = useAppStore.getState;

afterEach(closeOutliner);

const toasts = () => state().toasts.map((toast) => toast.message);

/** The caret leaves the outline, and every answer comes. */
async function leave(shell: Awaited<ReturnType<typeof openOutliner>>['shell']) {
  if (activeField()) fireEvent.blur(activeField()!);
  await shell.settle();
}

describe('letters typed right after a Backspace that joins two blocks', () => {
  it('are on the screen at once, and between the two texts after it', async () => {
    const { shell } = await openOutliner(['pierwszy', 'ostatni']);
    openBlock(0);
    press('Enter');
    await shell.settle();
    type('kot');
    press('Home');
    press('Backspace');
    type('quź');
    // The text on the screen is the one being typed into, whatever block holds it by now.
    expect(shown()).toBe('quź|kot');
    await shell.settle();
    expect(shown()).toBe('pierwszyquź|kot');
    type('w');
    await leave(shell);
    expect(await shell.note()).toEqual(['pierwszyquźwkot', 'ostatni']);
    expect(toasts()).toEqual([]);
  });

  it('stay with the text when the first save is on its way, the join itself, or neither', async () => {
    for (const answered of [0, 1, 2]) {
      const { shell } = await openOutliner(['pierwszy', 'żółw']);
      openBlock(1);
      type('!');
      press('Home');
      press('Backspace');
      type('a');
      for (let i = 0; i < answered; i += 1) {
        await shell.answer();
        type(String(i));
      }
      await shell.settle();
      const typed = `a${'01'.slice(0, answered)}`;
      expect(shown()).toBe(`pierwszy${typed}|żółw!`);
      await leave(shell);
      expect(await shell.note()).toEqual([`pierwszy${typed}żółw!`]);
      closeOutliner();
    }
  });

  it('keep the other keys that follow in their order', async () => {
    const { shell } = await openOutliner(['ala', 'ma kota']);
    openBlock(1, 0);
    press('Backspace');
    type(' x');
    press('Enter');
    type('nowy ');
    press('Tab');
    type('ś');
    await shell.settle();
    expect(shown()).toBe('nowy ś|ma kota');
    await leave(shell);
    expect(await shell.note()).toEqual(['ala x', '  nowy śma kota']);
  });

  it('are in the note when another block is chosen before the answer', async () => {
    const { shell } = await openOutliner(['ala', 'ma kota', 'trzeci']);
    openBlock(1, 0);
    press('Backspace');
    type(' ');
    openBlock(2);
    type('!');
    await shell.settle();
    expect(shown()).toBe('trzeci!|');
    await leave(shell);
    expect(await shell.note()).toEqual(['ala ma kota', 'trzeci!']);
    expect(toasts()).toEqual([]);
  });

  it('stay in their block when the join is refused', async () => {
    const { shell } = await openOutliner(['ala', 'ma kota']);
    shell.refuses = ({ type: kind }) => kind === 'mergeWithPrevious';
    openBlock(1, 0);
    press('Backspace');
    type('ź');
    await shell.settle();
    expect(shown()).toBe('ź|ma kota');
    expect(toasts()).toEqual(['dysk pełny']);
    await leave(shell);
    expect(await shell.note()).toEqual(['ala', 'źma kota']);
  });

  it('are a composition that goes on in the joined text', async () => {
    const { shell } = await openOutliner(['ala', 'kot']);
    const field = openBlock(1, 0);
    press('Backspace');
    fireEvent.compositionStart(field);
    fireEvent.change(field, { target: { value: 'zóakot', selectionStart: 3, selectionEnd: 3 } });
    await shell.settle();
    expect(shown()).toBe('alazóa|kot');
    await leave(shell);
    expect(await shell.note()).toEqual(['alazóakot']);
  });
});

describe('the empty block of an Enter that was left', () => {
  it.each([
    ['typed into as it goes away', 'gęś', ['ala', 'gęś', 'ma', 'kota']],
    ['cut as it goes away', 'gęś|żółw', ['ala', 'gęś', 'żółw', 'ma', 'kota']],
    ['only looked at', '', ['ala', 'ma', 'kota']],
  ])('is there when it is %s', async (_name, keys, note) => {
    const { shell } = await openOutliner(['ala', 'ma', 'kota']);
    openBlock(0);
    press('Enter');
    await shell.settle();
    openBlock(3);
    openBlock(1);
    for (const key of keys) press(key === '|' ? 'Enter' : key);
    await shell.settle();
    if (keys === 'gęś') expect(shown()).toBe('gęś|');
    await leave(shell);
    expect(await shell.note()).toEqual(note);
    expect(toasts()).toEqual([]);
  });
});

describe('keys pressed after an Enter that is on its way', () => {
  it('join the next block to the one above when the empty one between them goes away', async () => {
    const { shell } = await openOutliner(['ala', 'ma kota']);
    openBlock(0);
    press('Enter');
    await shell.settle();
    openBlock(2);
    press('Home');
    press('Backspace');
    type(' żółta ');
    await shell.settle();
    expect(shown()).toBe('ala żółta |ma kota');
    await leave(shell);
    expect(await shell.note()).toEqual(['ala żółta ma kota']);
    expect(toasts()).toEqual([]);
  });

  it('are in the new block when the person has gone to another one', async () => {
    const { shell } = await openOutliner(['ala', 'inny']);
    openBlock(0);
    press('Enter');
    type('druga ');
    press('Tab');
    type('żółć');
    press('Enter');
    type('trzecia');
    openBlock(1);
    await shell.settle();
    expect(shown()).toBe('inny|');
    await leave(shell);
    expect(await shell.note()).toEqual(['ala', '  druga żółć', '  trzecia', 'inny']);
  });

  it('are in the note when the view is closed', async () => {
    const { shell, unmount } = await openOutliner(['ala']);
    openBlock(0);
    press('Enter');
    type('gęś');
    unmount();
    await shell.settle();
    expect(await shell.note()).toEqual(['ala', 'gęś']);
    expect(toasts()).toEqual([]);
  });

  it('do not stand in the way of what is typed into its block again', async () => {
    const { shell } = await openOutliner(['ala', 'inny']);
    openBlock(0);
    press('Enter');
    await act(async () => {});
    type('druga');
    openBlock(1);
    openBlock(0);
    type('!');
    openBlock(1);
    await leave(shell);
    expect(await shell.note()).toEqual(['ala!', 'druga', 'inny']);
  });

  it('are handed over when the view is closed and they cannot be saved', async () => {
    const { shell, unmount } = await openOutliner(['ala']);
    shell.refuses = ({ type: kind }) => kind === 'updateBlock';
    openBlock(0);
    press('Enter');
    type('gęś');
    unmount();
    await shell.settle();
    expect(toasts()).toEqual([expect.stringContaining('gęś')]);
  });

  it('go into the block as it is when the Enter is refused', async () => {
    const { shell } = await openOutliner(['ala ma']);
    shell.refuses = ({ type: kind }) => kind === 'splitBlock';
    openBlock(0, 3);
    press('Enter');
    type(' źle');
    await shell.settle();
    expect(shown()).toBe('ala źle| ma');
    await leave(shell);
    expect(await shell.note()).toEqual(['ala źle ma']);
  });
});

describe('typing while a Tab is on its way', () => {
  it('goes on in the field, also when it takes back what was typed before', async () => {
    const { shell } = await openOutliner(['ala', 'ma']);
    openBlock(1);
    type('x');
    press('Tab');
    press('Backspace');
    expect(shown()).toBe('ma|');
    await shell.settle();
    expect(shown()).toBe('ma|');
    await leave(shell);
    expect(await shell.note()).toEqual(['ala', '  ma']);
  });
});

describe('a task typed with its mark', () => {
  const start = async (text: string) => {
    const app = await openOutliner(['ala', 'm', 'koń']);
    app.shell.readsMarks = true;
    openBlock(1);
    press('Backspace');
    type(text);
    return app;
  };
  /** The caret after `text` in the field. */
  const putCaret = (after: string) => {
    const field = activeField()!;
    const at = field.value.indexOf(after) + after.length;
    field.setSelectionRange(at, at);
  };

  it.each(['TODO ', '[ ] ', ''])('is cut by Enter where the caret is (%j)', async (mark) => {
    for (const [after, head, tail] of [
      [mark, '', 'kup żółte mleko'],
      ['k', 'k', 'up żółte mleko'],
      ['kup żół', 'kup żół', 'te mleko'],
      ['mleko', 'kup żółte mleko', ''],
    ] as const) {
      const { shell } = await start(`${mark}kup żółte mleko`);
      putCaret(after);
      press('Enter');
      type('x');
      await shell.settle();
      expect(shown()).toBe(`x|${tail}`);
      // (Counted after the mark, as the shell counts it.)
      expect(shell.commands).toContainEqual(
        expect.objectContaining({ type: 'splitBlock', offset: head.length }),
      );
      await leave(shell);
      expect(await shell.note()).toEqual(['ala', head, `x${tail}`, 'koń']);
      closeOutliner();
    }
  });

  it('keeps the caret in its place when a Tab makes it one', async () => {
    const { shell } = await start('TODO kup mleko');
    putCaret('kup');
    press('Tab');
    type(' żółte');
    await shell.settle();
    expect(shown()).toBe('kup żółte| mleko');
    await leave(shell);
    expect(await shell.note()).toEqual(['ala', '  kup żółte mleko', 'koń']);
  });

  it('is joined without it, with what is typed meanwhile', async () => {
    const { shell } = await start('TODO kup');
    press('Home');
    press('Backspace');
    type(', ');
    await shell.settle();
    expect(shown()).toBe('ala, |kup');
    await leave(shell);
    expect(await shell.note()).toEqual(['ala, kup', 'koń']);
  });
});

describe('keys that wait when an encrypted note locks', () => {
  it.each([
    ['the block is open', () => {}],
    ['another block is', () => void openBlock(1)],
  ])('are told, and nothing more is sent, when %s', async (_name, then) => {
    for (const locked of ['updateBlock', 'splitBlock']) {
      const { shell } = await openOutliner(['ala', 'inny']);
      shell.locks = ({ type: kind }) => kind === locked;
      openBlock(0);
      type('!');
      press('Enter');
      type('żółw');
      then();
      await shell.settle();
      expect(shell.commands.at(-1)?.type).toBe(locked);
      expect(toasts()).toEqual([expect.stringContaining('żółw')]);
      closeOutliner();
    }
  });
});

describe('a key that means what the step on its way makes', () => {
  it.each([
    ['Escape', {}],
    ['[', { ctrlKey: true }],
  ])("is Vim's end of the typing: %s %o", async (key, mods) => {
    const { shell } = await openOutliner(['ala', 'ma']);
    const seen: Array<string | null> = [];
    const { vimModeEnabled, vimMode, feedVimKey } = state();
    onTestFinished(() => useAppStore.setState({ vimModeEnabled, vimMode, feedVimKey }));
    const feed = async () => {
      seen.push(shown());
      return null;
    };
    act(() => useAppStore.setState({ vimModeEnabled: true, vimMode: 'insert', feedVimKey: feed }));
    openBlock(1);
    press('Home');
    press('Backspace');
    type('x');
    press(key, mods);
    await act(async () => {});
    expect(seen).toEqual([]);
    await shell.settle();
    expect(seen).toEqual(['alax|ma']);
    await leave(shell);
    expect(await shell.note()).toEqual(['alaxma']);
  });

  it('goes up from the block as it is moved', async () => {
    const { shell } = await openOutliner(['ala', 'ma', 'kota']);
    openBlock(0);
    press('ArrowDown', { altKey: true });
    press('ArrowUp');
    type('!');
    await shell.settle();
    expect(shown()).toBe('ma!|');
    await leave(shell);
    expect(await shell.note()).toEqual(['ma!', 'ala', 'kota']);
  });

  it('goes to the end past the date a task gets', async () => {
    const { shell } = await openOutliner(['kup']);
    shell.readsMarks = true;
    openBlock(0);
    press('Enter', { ctrlKey: true });
    press('End');
    type('!');
    await shell.settle();
    expect(shown()).toBe('kup ✅ 2026-12-24!|');
  });

  it('goes before the text, not before a mark just typed', async () => {
    const { shell } = await openOutliner(['ala', 'kup']);
    shell.readsMarks = true;
    openBlock(1, 0);
    type('TODO ');
    press('Tab');
    press('Home');
    type('ż');
    press('End');
    type('!');
    await shell.settle();
    expect(shown()).toBe('żkup!|');
    await leave(shell);
    expect(await shell.note()).toEqual(['ala', '  żkup!']);
  });

  it('goes back to the block just added from the row for the next one', async () => {
    for (const back of ['Backspace', 'ArrowUp']) {
      const { shell } = await openOutliner(['ala']);
      fireEvent.click(document.querySelector('[data-testid="outliner-append-trigger"]')!);
      type('druga');
      press('Enter');
      press(back);
      type('!');
      await shell.settle();
      expect(shown()).toBe('druga!|');
      await leave(shell);
      expect(await shell.note()).toEqual(['ala', 'druga!']);
      closeOutliner();
    }
  });
});

describe('typing while the box of a task is ticked', () => {
  it.each(['stays', 'is left'])('goes on before its date, when the block %s', async (then) => {
    const { shell } = await openOutliner(['kup', 'koń']);
    shell.readsMarks = true;
    openBlock(0);
    type('!');
    press('Enter', { ctrlKey: true });
    type(' żur');
    if (then === 'is left') openBlock(1);
    await shell.settle();
    if (then === 'stays') expect(shown()).toBe('kup! żur| ✅ 2026-12-24');
    await leave(shell);
    expect(await shell.note()).toEqual(['kup! żur ✅ 2026-12-24', 'koń']);
    expect(toasts()).toEqual([]);
  });
});

describe('a mark just typed on a task that is ticked at once', () => {
  it('takes no text with it', async () => {
    const { shell } = await openOutliner(['m']);
    shell.readsMarks = true;
    openBlock(0);
    press('Backspace');
    type('[ ] kup żur');
    press('Enter', { ctrlKey: true });
    press('Backspace');
    type('k');
    await shell.settle();
    expect(shown()).toBe('kup żuk| ✅ 2026-12-24');
  });
});

describe('typing in the row for a new block', () => {
  /** What the row does a frame after an answer. */
  const frames = () => act(() => new Promise<void>((resolve) => setTimeout(resolve, 60)));

  it('goes on where the caret is when the block before it gets its answer', async () => {
    const { shell } = await openOutliner(['ala']);
    fireEvent.click(document.querySelector('[data-testid="outliner-append-trigger"]')!);
    type('druga');
    press('ArrowLeft');
    await frames();
    expect(shown()).toBe('drug|a');
    press('Enter');
    type('trzecia');
    press('ArrowLeft');
    await shell.settle();
    await frames();
    expect(shown()).toBe('trzeci|a');
    type('!');
    await leave(shell);
    expect(await shell.note()).toEqual(['ala', 'druga', 'trzeci!a']);
  });
});

describe('a save that comes while a step is on its way', () => {
  const steps: Array<[string, KeyboardEventInit, string]> = [
    ['Tab', {}, '  max'],
    ['Tab', { shiftKey: true }, 'max'],
    ['ArrowUp', { altKey: true }, 'max'],
    ['ArrowDown', { altKey: true }, 'max'],
    ['.', { ctrlKey: true }, 'max'],
    ['Enter', { ctrlKey: true }, 'max'],
    ['Backspace', {}, 'alamax'],
  ];
  const saves: Array<[string, () => unknown]> = [
    ['Home', () => saveOpenFields()],
    ['a lock', () => flushActiveEdits()],
  ];
  const cases = steps.flatMap(([key, mods, line]) =>
    saves.flatMap(([by, save]) => [0, 1].map((answered) => ({ key, mods, line, by, save, answered }))),
  );

  it.each(cases)(
    'leaves what is typed there once: $key $mods, saved by $by after $answered answers',
    async ({ key, mods, line, save, answered }) => {
      const { shell } = await openOutliner(['ala', 'ma', 'koń']);
      openBlock(1);
      type('x');
      if (key === 'Backspace') press('Home');
      press(key, mods);
      if (answered) await shell.answer();
      type('y');
      act(() => void save());
      type('z');
      await shell.settle();
      await leave(shell);
      const expected = key === 'Backspace' ? 'alayzmax' : `${line}yz`;
      const note = await shell.note();
      expect(note).toContain(expected);
      expect(note).toHaveLength(key === 'Backspace' ? 2 : 3);
      expect(toasts()).toEqual([]);
    },
  );

  it('is that of a suggestion taken: the link is there once', async () => {
    for (const key of ['Tab', 'Backspace']) {
      const { shell } = await openOutliner(['ala', 'ma']);
      openBlock(1);
      type(' ');
      if (key === 'Backspace') press('Home');
      press(key);
      type('[[Lek');
      press('Enter');
      await shell.settle();
      await leave(shell);
      const note = (await shell.note()).join('|');
      expect(note.match(/\[\[[^\]]+\]\]/g)).toHaveLength(1);
      expect(note).not.toContain('Lek]');
      expect(note).toMatch(key === 'Tab' ? /^ala\| {2}ma \[\[[^|]*\]\]$/ : /^ala\[\[[^|]*\]\]ma $/);
      expect(toasts()).toEqual([]);
      closeOutliner();
    }
  });
});

describe('a block left with several keys waiting', () => {
  it('has the text of a refused Enter as what the next one is made from', async () => {
    const { shell } = await openOutliner(['ala', 'inny']);
    let splits = 0;
    shell.refuses = ({ type: kind }) => kind === 'splitBlock' && (splits += 1) === 2;
    openBlock(0);
    press('Enter');
    type('druga');
    press('Enter');
    type('trzecia');
    openBlock(1);
    await shell.settle();
    expect(await shell.note()).toEqual(['ala', 'drugatrzecia', 'inny']);
    expect(toasts()).toEqual(['dysk pełny']);
  });

  it('goes where the keys go: up, down, to a date, away from the text with Escape', async () => {
    const { shell } = await openOutliner(['ala', 'ma', 'kota', 'inny']);
    openBlock(1);
    type('!');
    press('ArrowUp');
    type('1');
    press('ArrowDown');
    type('2');
    press('ArrowDown');
    press('ArrowDown', { altKey: true });
    type('3');
    press('Tab');
    press('Escape');
    type('nic');
    openBlock(3);
    await shell.settle();
    expect(await shell.note()).toEqual(['ala1', 'ma!2', 'inny', '  kota3']);
    expect(toasts()).toEqual([]);
  });

  it('goes on in the block the person came back to meanwhile', async () => {
    const { shell } = await openOutliner(['ala', 'ma', 'inny']);
    openBlock(1);
    type('!');
    press('ArrowUp');
    type(' i ola');
    openBlock(2);
    openBlock(0);
    press('Home');
    type('– ');
    await leave(shell);
    expect(await shell.note()).toEqual(['– ala i ola', 'ma!', 'inny']);
    expect(toasts()).toEqual([]);
  });

  it('is left with what its keys make of it when it is typed into again meanwhile', async () => {
    const { shell } = await openOutliner(['ala', 'ma kota', 'inny']);
    const field = openBlock(1);
    field.setSelectionRange(2, 2);
    press('Enter');
    type('druga ');
    openBlock(2);
    openBlock(1);
    // (Where the caret is put before the first key counts.)
    press('Home');
    type('nie ');
    press('End');
    type('!');
    await leave(shell);
    expect(await shell.note()).toEqual(['ala', 'nie ma!', 'druga  kota', 'inny']);
    expect(toasts()).toEqual([]);
  });

  it('is the block its text went to, when a join took it there meanwhile', async () => {
    const { shell } = await openOutliner(['ala', 'ma kota', 'inny']);
    const field = openBlock(1);
    field.setSelectionRange(0, 0);
    press('Backspace');
    type(' ');
    openBlock(2);
    openBlock(1);
    type('!');
    await shell.settle();
    expect(shown()).toBe('ala ma kota!|');
    await leave(shell);
    expect(await shell.note()).toEqual(['ala ma kota!', 'inny']);
    expect(toasts()).toEqual([]);
  });

  it.each([
    ['not saved yet', 0],
    ['saved on its way', 1],
  ])('takes a block along that is typed into meanwhile, its text %s', async (_name, isSaved) => {
    const { shell } = await openOutliner(['ala', 'ma', 'kota', 'inny']);
    openBlock(2);
    for (const key of ['Home', 'Backspace', 'Home', 'Backspace']) press(key);
    openBlock(1);
    type(' żółtego ');
    if (isSaved) act(() => void saveOpenFields());
    await shell.settle();
    expect(shown()).toBe('alama żółtego |kota');
    await leave(shell);
    expect(await shell.note()).toEqual(['alama żółtego kota', 'inny']);
    expect(toasts()).toEqual([]);
  });

  it('is the row for a new block, whose keys do there what they would have done', async () => {
    const row = '[data-testid="outliner-append-trigger"]';
    for (const [keys, end] of [
      ['druga Enter ArrowUp !', ['druga!']],
      ['druga Enter Backspace !', ['druga!']],
      ['druga Enter Tab trzecia', ['druga', '  trzecia']],
      ['druga Enter trz Tab ecia', ['druga', '  trzecia']],
      ['druga Enter Tab trzecia Enter czwarta', ['druga', '  trzecia', '  czwarta']],
      ['druga Enter trzecia ArrowUp !', ['druga!', 'trzecia']],
    ] as const) {
      for (const how of ['another block', 'the end of the view']) {
        const { shell, unmount } = await openOutliner(['ala']);
        fireEvent.click(document.querySelector(row)!);
        for (const key of keys.split(' ')) {
          if (/^[A-Z]/.test(key)) press(key);
          else type(key);
        }
        if (how === 'another block') openBlock(0);
        else unmount();
        await shell.settle();
        expect(await shell.note(), `${keys}, left by ${how}`).toEqual(['ala', ...end]);
        expect(toasts()).toEqual([]);
        closeOutliner();
      }
    }
  });
});

describe('the row for a new block, saved while it stays open', () => {
  it('is no block above itself for the next key', async () => {
    const { shell } = await openOutliner(['ala']);
    fireEvent.click(document.querySelector('[data-testid="outliner-append-trigger"]')!);
    type('druga');
    act(() => void saveOpenFields());
    press('ArrowUp');
    type('!');
    await shell.settle();
    expect(shown()).toBe('ala!|');
    await leave(shell);
    expect(await shell.note()).toEqual(['ala!', 'druga']);
    expect(toasts()).toEqual([]);
  });
});

describe('another page shown while keys wait', () => {
  it('has bases and saves of its own, whatever its blocks are called', async () => {
    const { shell } = await openOutliner(['ala', 'druga'], ['beta', 'gamma', 'delta']);
    openBlock(0);
    press('Enter');
    type('gęś');
    await showPage(NEXT_PAGE);
    // The block Enter makes has the name of the third one here, and its save the text typed here.
    const field = openBlock(2);
    fireEvent.change(field, { target: { value: 'gęś' } });
    openBlock(1);
    await shell.settle();
    expect(await shell.note(NEXT_PAGE)).toEqual(['beta', 'gamma', 'gęś']);
    openBlock(2);
    type('!');
    await leave(shell);
    expect(await shell.note(NEXT_PAGE)).toEqual(['beta', 'gamma', 'gęś!']);
    expect(await shell.note()).toEqual(['ala', 'gęś', 'druga']);
    expect(toasts()).toEqual([]);
  });

  it('takes nothing of a text typed into a block of the same name', async () => {
    const { shell } = await openOutliner(['ala', 'druga'], ['beta', 'gamma']);
    openBlock(1);
    type(' żółw');
    await showPage(NEXT_PAGE);
    expect(document.body.textContent).not.toContain('żółw');
    await showPage(PAGE);
    await shell.settle();
    expect(await shell.note(NEXT_PAGE)).toEqual(['beta', 'gamma']);
    expect(await shell.note()).toEqual(['ala', 'druga żółw']);
  });
});

describe('an undo and a redo', () => {
  it('keep what is typed until they are answered', async () => {
    const { shell } = await openOutliner(['ala']);
    openBlock(0);
    type(' ma');
    press('Enter');
    type('kota');
    await shell.settle();
    press('z', { ctrlKey: true });
    press('z', { ctrlKey: true });
    type(' żabę');
    await shell.settle();
    expect(shown()).toBe('ala ma żabę|');
    // A redo has nothing to bring back after that, and takes nothing away.
    press('y', { ctrlKey: true });
    type('!');
    await shell.settle();
    expect(shown()).toBe('ala ma żabę!|');
    await leave(shell);
    expect(await shell.note()).toEqual(['ala ma żabę!']);
  });
});

describe('a block made a task with the slash command', () => {
  it.each([
    ['/zad', 'x|', 'waits'],
    ['/zad', 'x|', 'comes at once'],
    ['kup mleko /zad', 'kup mleko x|', 'waits'],
    ['kup mleko /zad', 'kup mleko x|', 'comes at once'],
    ['/zad|kup żółw', 'x|kup żółw', 'comes at once'],
  ])('is saved without the command: %j becomes %j, the answer %s', async (typed, on, answer) => {
    const { shell } = await openOutliner(['ala', 'ma']);
    shell.holds = () => answer === 'waits';
    const field = openBlock(1);
    const at = typed.split('|')[0]!.length;
    fireEvent.change(field, {
      target: { value: typed.replace('|', ''), selectionStart: at, selectionEnd: at },
    });
    // (The step has its turn before React's next one, as in a browser: a plain press() hides the fault.)
    await act(async () => {
      press('Enter');
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    type('x');
    expect(shown()).toBe(on);
    await shell.settle();
    expect(shown()).toBe(on);
    await leave(shell);
    expect(await shell.note()).toEqual(['ala', on.replace('|', '')]);
    expect(state().activePage!.blocks[1]!.isTask).toBe(true);
    expect(JSON.stringify(shell.commands)).not.toContain('/zad');
    expect(toasts()).toEqual([]);
  });
});

describe('a caret inside the mark of a task just typed', () => {
  it.each([
    ['[ ] kup', 3, ' x'],
    ['TODO kup', 4, ' x'],
  ])('is before the text for what is typed during a Tab (%j at %i)', async (text, at, keys) => {
    const { shell } = await openOutliner(['ala', 'ma']);
    shell.readsMarks = true;
    fireEvent.change(openBlock(1), { target: { value: text, selectionStart: at, selectionEnd: at } });
    press('Tab');
    type(keys);
    await shell.settle();
    expect(shown()).toBe(`${keys}|kup`);
    await leave(shell);
    expect(await shell.note()).toEqual(['ala', `  ${keys}kup`]);
  });
});

describe('the text of a step that is refused', () => {
  it.each(['Tab', 'Enter'])('is a draft still after %s, and saved when the block is left', async (key) => {
    const { shell } = await openOutliner(['ala', 'ma']);
    openBlock(1);
    type(' żółw');
    shell.refuses = () => true;
    press(key);
    await shell.settle();
    shell.refuses = () => false;
    expect(shown()).toBe('ma żółw|');
    expect(unsavedTexts()).toEqual(['ma żółw']);
    await leave(shell);
    expect(await shell.note()).toEqual(['ala', 'ma żółw']);
  });
});

it('joins nothing to the heading that says the title and is not shown', async () => {
  const { shell } = await openOutliner(['ala']);
  const heading = `# ${state().activePage!.title}`;
  await shell.base.call('page.write', { pageId: PAGE, content: `${heading}\n\n- ala\n- ma\n` });
  await showPage(PAGE);
  openBlock(0, 0);
  press('Tab');
  press('Home');
  press('Backspace');
  type('xy');
  await leave(shell);
  expect(await shell.note()).toEqual([heading, '  xyala', 'ma']);
});

it('leaves the caret in the block of the Enter that is done again', async () => {
  const { shell } = await openOutliner(['ala', 'koniec']);
  openBlock(0);
  press('Enter');
  await shell.settle();
  type('ma');
  for (const key of ['z', 'z', 'y', 'y']) {
    press(key, { ctrlKey: true });
    await shell.settle();
  }
  expect(shown()).toBe('ma|');
  type('!');
  await leave(shell);
  expect(await shell.note()).toEqual(['ala', 'ma!', 'koniec']);
});

it.each(['Enter', 'undo'])('a text put in the place of a selection leaves the old text alone (%s)', async (step) => {
  const { shell } = await openOutliner(['ala', 'kota', 'psy']);
  const field = openBlock(1);
  if (step === 'undo') type('!');
  if (step === 'undo') await act(async () => void flushActiveEdits());
  press(step === 'undo' ? 'z' : 'Enter', { ctrlKey: step === 'undo' });
  type('raz');
  field.setSelectionRange(0, field.value.length);
  fireEvent.select(field);
  // (A paste, or a letter without a key of its own.)
  fireEvent.change(field, { target: { value: 'ż', selectionStart: 1, selectionEnd: 1 } });
  await leave(shell);
  const expected = step === 'undo' ? ['ala', 'kotarazż', 'psy'] : ['ala', 'kota', 'razż', 'psy'];
  expect(await shell.note()).toEqual(expected);
});

it.each([
  ['ArrowDown', ['ala', 'kota', 'psyPQ']],
  ['ArrowUp', ['alaPQ', 'kota', 'psy']],
])('a paste after %s from a selected text leaves the one it comes to', async (key, note) => {
  const { shell } = await openOutliner(['ala', 'kota', 'psy']);
  const field = openBlock(1);
  field.setSelectionRange(0, 4);
  fireEvent.select(field);
  press(key);
  fireEvent.change(field, { target: { value: 'PQ', selectionStart: 2, selectionEnd: 2 } });
  await leave(shell);
  expect(await shell.note()).toEqual(note);
});

it('a letter after Ctrl+A in an empty block goes nowhere, as when one waits', async () => {
  const { shell } = await openOutliner(['ala', 'kota', 'psy']);
  openBlock(1);
  press('Enter');
  press('a', { ctrlKey: true });
  type('x');
  await shell.settle();
  await leave(shell);
  expect((await shell.note()).join('')).not.toContain('x');
});

it.each([
  ['Shift+ArrowLeft', { shiftKey: true }, 'ala mżkota'],
  ['Ctrl+ArrowLeft', { ctrlKey: true }, 'ala żmakota'],
])('%s right after a join goes into the text above', async (_name, mods, text) => {
  const { shell } = await openOutliner(['ala ma', 'kota', 'psy']);
  openBlock(1, 0);
  press('Backspace');
  press('ArrowLeft', mods);
  type('ż');
  await leave(shell);
  expect(await shell.note()).toEqual([text, 'psy']);
});

describe('a click of the person while two steps are on their way', () => {
  it.each([
    ['ArrowLeft', 4, 'kotażó'],
    ['ArrowRight', 1, 'kżóota'],
    ['Home', 2, 'kożóta'],
  ])('puts the caret there, also after %s', async (key, at, text) => {
    const { shell } = await openOutliner(['ala', 'kota', 'psy']);
    const field = openBlock(1);
    press('Tab');
    press('Tab', { shiftKey: true });
    press(key);
    field.setSelectionRange(at, at);
    fireEvent.click(field);
    type('żó');
    await leave(shell);
    expect(await shell.note()).toEqual(['ala', text, 'psy']);
  });
});

it.each([
  ['a letter', ['z'], 'z'],
  ['Backspace and a letter', ['Backspace', 'z'], 'z'],
])('what the browser selects while two steps are on their way gives way to %s', async (_name, keys, text) => {
  const { shell } = await openOutliner(['ala', 'kota', 'psy']);
  const field = openBlock(1);
  press('Tab');
  press('Tab', { shiftKey: true });
  // (Ctrl+A: the browser selects, and no key of the editor's is pressed.)
  field.setSelectionRange(0, field.value.length);
  fireEvent.select(field);
  for (const key of keys) press(key);
  await leave(shell);
  expect(await shell.note()).toEqual(['ala', text, 'psy']);
});

describe('a key that selects or moves by words while keys wait', () => {
  it.each([
    ['Enter', 'ż', 'a', { ctrlKey: true }, ['ala', 'kota', 'x', 'psy']],
    ['Enter', 'że ó', 'ArrowLeft', { ctrlKey: true }, ['ala', 'kota', 'że xó', 'psy']],
    ['Enter', 'żó', 'ArrowLeft', { shiftKey: true }, ['ala', 'kota', 'żx', 'psy']],
    ['Enter', 'żó', 'Home', { shiftKey: true }, ['ala', 'kota', 'x', 'psy']],
    ['Tab', ' ż', 'ArrowLeft', { ctrlKey: true }, ['ala', '  kota xż', 'psy']],
  ])('does so in the text that is there by then (%s, "%s", %s %j)', async (step, typed, key, mods, note) => {
    const { shell } = await openOutliner(['ala', 'kota', 'psy']);
    openBlock(1);
    press(step);
    if (step === 'Tab') press(step);
    type(typed);
    press(key, mods);
    type('x');
    await leave(shell);
    expect(await shell.note()).toEqual(note);
  });
});

it('letters without a key stay in their order when the field is drawn again behind them', async () => {
  const { shell } = await openOutliner(['ala', 'kota', 'psy']);
  const field = openBlock(1, 0);
  press('Backspace');
  press('Tab');
  for (const letter of 'żó') {
    fireEvent.change(field, { target: { value: `${letter}kota`, selectionStart: 1, selectionEnd: 1 } });
    // (Chromium puts the caret at the end of a text it draws again.)
    field.setSelectionRange(4, 4);
    press('z');
  }
  await leave(shell);
  expect(await shell.note()).toEqual(['  alażzózkota', 'psy'].map((line) => line.trimStart()));
});

it('a letter without a key comes after the Backspace that took the selection away', async () => {
  const { shell } = await openOutliner(['ala', 'kota', 'psy']);
  const field = openBlock(1);
  press('Tab');
  press('Tab', { shiftKey: true });
  field.setSelectionRange(3, 4);
  fireEvent.select(field);
  press('Backspace');
  fireEvent.change(field, { target: { value: 'kotż', selectionStart: 4, selectionEnd: 4 } });
  await leave(shell);
  expect(await shell.note()).toEqual(['ala', 'kotż', 'psy']);
});

describe('a cut while keys wait', () => {
  it.each([
    ['two steps', ['Tab', 'Shift+Tab'], ['ala', 'kota', 'psy'], 'kota'],
    ['an Enter', ['Enter', 'r', 'a', 'z'], ['ala', 'kota', 'raz', 'psy'], 'raz'],
  ])('takes what Ctrl+A selects then, so that a paste puts it back (%s)', async (_name, keys, note, text) => {
    const { shell } = await openOutliner(['ala', 'kota', 'psy']);
    const field = openBlock(1);
    for (const key of keys) press(key.replace('Shift+', ''), { shiftKey: key.startsWith('Shift') });
    const isBrowsers = fireEvent.keyDown(field, { key: 'a', ctrlKey: true });
    if (isBrowsers) field.setSelectionRange(0, field.value.length);
    fireEvent.select(field);
    let clipboard = 'schowek';
    const setData = (_kind: string, data: string) => void (clipboard = data);
    fireEvent.cut(field, { clipboardData: { setData } });
    expect(clipboard).toBe(text);
    const { value, selectionStart: start, selectionEnd: end } = field;
    const to = value.slice(0, start) + clipboard + value.slice(end);
    const caret = start + clipboard.length;
    fireEvent.change(field, { target: { value: to, selectionStart: caret, selectionEnd: caret } });
    await leave(shell);
    expect(await shell.note()).toEqual(note);
  });
});

it.each([
  ['a join', 'Backspace', false, ['alakota', 'psy']],
  ['an undo', 'z', true, ['ala', 'kota', 'psy']],
])('a paste right after a cut that is not known yet puts no older text in its place (%s)', async (_name, key, ctrlKey, note) => {
  const { shell } = await openOutliner(['ala', 'kota', 'psy']);
  const field = openBlock(1, 0);
  if (ctrlKey) type('!');
  if (ctrlKey) await act(async () => void flushActiveEdits());
  press(key, { ctrlKey });
  fireEvent.keyDown(field, { key: 'a', ctrlKey: true });
  const as = { getData: () => 'schowek', setData: () => {}, types: ['text/plain'], items: [], files: [] };
  fireEvent.cut(field, { clipboardData: as });
  // (`false`: the browser pastes nothing.)
  expect(fireEvent.paste(field, { clipboardData: as })).toBe(false);
  await leave(shell);
  expect(await shell.note()).toEqual(note);
});

describe('a cut while keys wait, after others that select', () => {
  const setUp = async (selects: [number, number]) => {
    const { shell } = await openOutliner(['ala', 'kota pies', 'psy']);
    const field = openBlock(1);
    act(() => field.setSelectionRange(...selects));
    let clipboard = 'schowek';
    const as = {
      setData: (_kind: string, data: string) => void (clipboard = data),
      getData: () => clipboard,
      types: ['text/plain'],
      items: [],
      files: [],
    };
    const cut = () => {
      const { value, selectionStart: start, selectionEnd: end } = field;
      if (!fireEvent.cut(field, { clipboardData: as }) || start === end) return;
      clipboard = value.slice(start, end);
      const to = value.slice(0, start) + value.slice(end);
      fireEvent.change(field, { target: { value: to, selectionStart: start, selectionEnd: start } });
    };
    return { shell, field, cut, copied: () => clipboard };
  };

  it('takes what is selected by then, not what was before the steps', async () => {
    const { shell, field, cut, copied } = await setUp([5, 9]);
    press('Tab');
    press('Tab', { shiftKey: true });
    press('a', { ctrlKey: true });
    cut();
    expect(copied()).toBe('kota pies');
    // (A paste of what the field showed selected would be no change of it.)
    expect(field.selectionStart).toBe(field.selectionEnd);
    type('b');
    await leave(shell);
    expect(await shell.note()).toEqual(['ala', 'b', 'psy']);
  });

  it('takes what Enter brought into the new block with it', async () => {
    const { shell, cut, copied } = await setUp([5, 9]);
    press('Enter');
    type('raz');
    press('a', { ctrlKey: true });
    cut();
    expect(copied()).toBe('razpies');
    await leave(shell);
    expect(await shell.note()).toEqual(['ala', 'kota ', '', 'psy']);
  });

  it('leaves what is not known yet, also from what is typed next', async () => {
    const { shell, cut } = await setUp([0, 0]);
    press('Backspace');
    press('a', { ctrlKey: true });
    cut();
    type('b');
    await leave(shell);
    expect(await shell.note()).toEqual(['alakota piesb', 'psy']);
  });

  it('with Shift+Delete is the browser’s', async () => {
    const { shell, field, cut, copied } = await setUp([9, 9]);
    press('Tab');
    press('Tab', { shiftKey: true });
    press('a', { ctrlKey: true });
    expect(fireEvent.keyDown(field, { key: 'Delete', shiftKey: true })).toBe(true);
    cut();
    expect(copied()).toBe('kota pies');
    await leave(shell);
    expect(await shell.note()).toEqual(['ala', '', 'psy']);
  });
});

it.each(['cut', 'none'])('a paste after a cut in the row for a new block puts no older text there (event: %s)', async (sent) => {
  const { shell } = await openOutliner(['ala']);
  fireEvent.click(document.querySelector('[data-testid="outliner-append-trigger"]')!);
  type('dwa');
  press('Enter');
  type('trzy');
  press('Tab');
  const field = activeField()!;
  fireEvent.keyDown(field, { key: 'a', ctrlKey: true });
  fireEvent.keyDown(field, { key: 'x', ctrlKey: true });
  const as = { getData: () => 'schowek', setData: () => {}, types: ['text/plain'], items: [], files: [] };
  // (A browser may tell of no cut in a field with nothing selected.)
  if (sent === 'cut') fireEvent.cut(field, { clipboardData: as });
  expect(fireEvent.paste(field, { clipboardData: as })).toBe(false);
  await leave(shell);
  expect(await shell.note()).toEqual(['ala', 'dwa', '  trzy']);
});

describe('a click back into the block an arrow key leaves', () => {
  it.each([
    ['ArrowDown', 1, ''],
    ['ArrowDown', 1, 'x'],
    ['ArrowUp', 1, ''],
    ['ArrowUp', 1, 'x'],
    ['ArrowDown', 2, ''],
    ['ArrowDown', 2, 'x'],
  ])('keeps the typing in that block (%s in %i, "%s" typed before it)', async (key, row, between) => {
    const { shell } = await openOutliner(['ala', 'ma', 'kota']);
    const field = openBlock(row);
    type('!');
    press(key);
    type(between);
    field.setSelectionRange(1, 1);
    fireEvent.click(field);
    type('żó');
    await shell.settle();
    type('ł');
    await leave(shell);
    const expected = ['ala', 'ma', 'kota'];
    expected[row] = `${expected[row]![0]}żół${expected[row]!.slice(1)}!`;
    const other = row + (key === 'ArrowDown' ? 1 : -1);
    if (between) expected[other] = `${expected[other] ?? ''}${between}`;
    expect(await shell.note()).toEqual(expected);
    expect(toasts()).toEqual([]);
  });

  it('has each letter once when another step follows', async () => {
    const { shell } = await openOutliner(['ala', 'ma', 'kota']);
    // (The task gets its date, which Enter takes along.)
    shell.readsMarks = true;
    const field = openBlock(1);
    type('!');
    act(() => void flushActiveEdits());
    press('Enter', { ctrlKey: true });
    type(' ż');
    press('Enter');
    type('ó');
    press('ArrowUp');
    field.setSelectionRange(1, 1);
    fireEvent.click(field);
    press('ArrowDown', { altKey: true });
    await shell.settle();
    await leave(shell);
    expect(await shell.note()).toEqual(['ala', 'ó ✅ 2026-12-24', 'ma! ż', 'kota']);
    expect(toasts()).toEqual([]);
  });

  it.each(['', 'x'])('does so when the arrow waited for a step before it ("%s" typed)', async (between) => {
    const { shell } = await openOutliner(['ala', 'ma', 'kota']);
    const field = openBlock(1);
    press('Tab');
    type('!');
    press('ArrowUp');
    type(between);
    field.setSelectionRange(1, 1);
    fireEvent.click(field);
    type('żół');
    await leave(shell);
    expect(await shell.note()).toEqual([`ala${between}`, '  mżóła!', 'kota']);
    expect(toasts()).toEqual([]);
  });
});

describe('a click back into the block an Enter leaves', () => {
  it('keeps text typed after clicking back behind "r" in the original block', async () => {
    const { shell } = await openOutliner(['raz']);
    const field = openBlock(0);
    press('Enter');
    field.setSelectionRange(1, 1);
    fireEvent.click(field);
    type('X');
    await shell.settle();
    expect(shown()).toBe('rX|az');
    await leave(shell);
    expect(await shell.note()).toEqual(['rXaz', '']);
    expect(toasts()).toEqual([]);
  });

  it('keeps text typed before the click in the new block and text after the click in the original', async () => {
    const { shell } = await openOutliner(['raz']);
    const field = openBlock(0);
    press('Enter');
    type('druga');
    field.setSelectionRange(1, 1);
    fireEvent.click(field);
    type('X');
    await shell.settle();
    expect(shown()).toBe('rX|az');
    await leave(shell);
    expect(await shell.note()).toEqual(['rXaz', 'druga']);
    expect(toasts()).toEqual([]);
  });

  it('keeps text typed after clicking back when Enter was typed with the block text still unsaved', async () => {
    const { shell } = await openOutliner(['ra']);
    const field = openBlock(0);
    type('z');
    press('Enter');
    field.setSelectionRange(1, 1);
    fireEvent.click(field);
    type('X');
    await shell.settle();
    expect(shown()).toBe('rX|az');
    await leave(shell);
    expect(await shell.note()).toEqual(['rXaz', '']);
    expect(toasts()).toEqual([]);
  });

  it('keeps text typed after clicking back when Enter waited for a Tab before it', async () => {
    const { shell } = await openOutliner(['ala', 'raz']);
    const field = openBlock(1);
    press('Tab');
    press('Enter');
    field.setSelectionRange(1, 1);
    fireEvent.click(field);
    type('X');
    await shell.settle();
    expect(shown()).toBe('rX|az');
    await leave(shell);
    expect(await shell.note()).toEqual(['ala', '  rXaz', '  ']);
    expect(toasts()).toEqual([]);
  });

  it('keeps text typed after clicking back when Enter splits in the middle of the block', async () => {
    const { shell } = await openOutliner(['raz dwa']);
    const field = openBlock(0, 3);
    press('Enter');
    field.setSelectionRange(1, 1);
    fireEvent.click(field);
    type('X');
    await shell.settle();
    expect(shown()).toBe('rX|az');
    await leave(shell);
    expect(await shell.note()).toEqual(['rXaz', ' dwa']);
    expect(toasts()).toEqual([]);
  });

  it('still places typed text in the new block when Enter is not followed by a click back', async () => {
    const { shell } = await openOutliner(['raz']);
    openBlock(0);
    press('Enter');
    type('X');
    await shell.settle();
    expect(shown()).toBe('X|');
    await leave(shell);
    expect(await shell.note()).toEqual(['raz', 'X']);
    expect(toasts()).toEqual([]);
  });

  it('keeps the caret behind "r" when clicking back before a delayed split resolves without typing yet', async () => {
    const { shell } = await openOutliner(['raz']);
    const field = openBlock(0);
    press('Enter');
    field.setSelectionRange(1, 1);
    fireEvent.click(field);
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 80));
    });
    await shell.settle();
    expect(shown()).toBe('r|az');
    type('X');
    await leave(shell);
    expect(await shell.note()).toEqual(['rXaz', '']);
    expect(toasts()).toEqual([]);
  });

  it('keeps text typed after clicking back when Enter is pressed at the start of a non-empty block', async () => {
    const { shell } = await openOutliner(['raz']);
    const field = openBlock(0, 0);
    press('Enter');
    field.setSelectionRange(1, 1);
    fireEvent.click(field);
    type('X');
    await shell.settle();
    expect(shown()).toBe('rX|az');
    await leave(shell);
    expect(await shell.note()).toEqual(['', 'rXaz']);
    expect(toasts()).toEqual([]);
  });
});
