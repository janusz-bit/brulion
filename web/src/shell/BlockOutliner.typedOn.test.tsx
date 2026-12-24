import { act, fireEvent } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { useAppStore } from '@/store/appStore';
import {
  activeField,
  closeOutliner,
  openBlock,
  openOutliner,
  press,
  shown,
  type,
} from '@/test/outlinerShell';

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

describe('keys pressed after an Enter that is on its way', () => {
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

// ── A walk of random keys ─────────────────────────────────────────────────────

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

interface Line {
  id: number;
  indent: number;
  text: string;
}

/** The outline as a person sees it: each key does its work at once. */
class Screen {
  lines: Line[];
  /** The note as it was before each change, for the undo. */
  private past: Line[][] = [];
  /** The text of the line the caret is in, as the note has it. */
  private saved: string;
  private nextId = 100;
  row: number;
  at: number;

  constructor(lines: string[], row: number) {
    this.lines = lines.map((line, id) => ({
      id,
      indent: (line.length - line.trimStart().length) / 2,
      text: line.trimStart(),
    }));
    this.row = row;
    this.at = this.line.text.length;
    this.saved = this.line.text;
  }

  get line(): Line {
    return this.lines[this.row]!;
  }

  get isLast(): boolean {
    return this.row === this.lines.length - 1;
  }

  private copy = (): Line[] => this.lines.map((line) => ({ ...line }));

  private subtreeEnd(row: number): number {
    let end = row + 1;
    while (end < this.lines.length && this.lines[end]!.indent > this.lines[row]!.indent) end += 1;
    return end;
  }

  /** The line's text goes to the note, which is one step of the undo. */
  private save() {
    if (this.line.text === this.saved) return;
    const before = this.copy();
    before[this.row]!.text = this.saved;
    this.past.push(before);
    this.saved = this.line.text;
  }

  private go(row: number, at: number) {
    this.row = row;
    this.at = at;
    this.saved = this.line.text;
  }

  private write(text: string, at: number) {
    this.line.text = text;
    this.at = at;
  }

  private shift(by: number) {
    this.save();
    this.past.push(this.copy());
    for (let row = this.row, end = this.subtreeEnd(this.row); row < end; row += 1) {
      this.lines[row]!.indent += by;
    }
  }

  press(key: string) {
    const { row, at, line } = this;
    const { text, indent } = line;
    switch (key) {
      case 'Enter':
        if (text.trim() === '' && indent > 0) return this.shift(-1);
        this.save();
        this.past.push(this.copy());
        line.text = text.slice(0, at);
        this.lines.splice(row + 1, 0, { id: (this.nextId += 1), indent, text: text.slice(at) });
        return this.go(row + 1, 0);
      case 'Tab':
        if (row > 0 && indent <= this.lines[row - 1]!.indent) return this.shift(1);
        return this.save();
      case 'Shift+Tab':
        return indent > 0 ? this.shift(-1) : this.save();
      case 'Backspace': {
        if (at > 0) return this.write(text.slice(0, at - 1) + text.slice(at), at - 1);
        if (row === 0) return indent > 0 && text === '' ? this.shift(-1) : undefined;
        this.save();
        this.past.push(this.copy());
        const above = this.lines[row - 1]!;
        const place = above.text.length;
        above.text += text;
        this.lines.splice(row, 1);
        for (let i = row; i < this.lines.length && this.lines[i]!.indent > indent; i += 1) {
          this.lines[i]!.indent = Math.min(this.lines[i]!.indent, above.indent + 1);
        }
        return this.go(row - 1, place);
      }
      case 'Delete':
        return this.write(text.slice(0, at) + text.slice(at + 1), at);
      case 'Home':
        this.at = 0;
        return undefined;
      case 'End':
        this.at = text.length;
        return undefined;
      case 'ArrowLeft':
        this.at = Math.max(0, at - 1);
        return undefined;
      case 'ArrowRight':
        this.at = Math.min(text.length, at + 1);
        return undefined;
      case 'ArrowUp':
      case 'ArrowDown': {
        const next = row + (key === 'ArrowUp' ? -1 : 1);
        if (!this.lines[next]) return undefined;
        this.save();
        return this.go(next, this.lines[next]!.text.length);
      }
      case 'Ctrl+Z': {
        this.save();
        const above = this.copy().slice(0, row).reverse();
        this.lines = this.past.pop() ?? this.lines;
        const here = this.lines.findIndex(({ id }) => id === line.id);
        if (here >= 0) {
          return this.go(here, this.lines[here]!.text === text ? at : this.lines[here]!.text.length);
        }
        // The line is gone with the Enter that made it: back to where that was pressed.
        const was = above.find(({ id }) => this.lines.some((l) => l.id === id));
        const near = Math.max(0, this.lines.findIndex(({ id }) => id === was?.id));
        const { text: now } = this.lines[near]!;
        return this.go(near, was && now.startsWith(was.text) ? was.text.length : now.length);
      }
      default:
        return this.write(text.slice(0, at) + key + text.slice(at), at + key.length);
    }
  }

  shown = () => `${this.line.text.slice(0, this.at)}|${this.line.text.slice(this.at)}`;
  note = () => this.lines.map(({ indent, text }) => `${'  '.repeat(indent)}${text}`);
}

const LETTERS = Array.from('aąbcćeęklłnńoóprsśzźżwy ');
const KEYS =
  'Enter Enter Tab Tab Shift+Tab Backspace Backspace Home Home End Delete ArrowLeft ArrowRight ArrowUp ArrowDown Ctrl+Z'.split(
    ' ',
  );
const NOTE = ['ala ma kota', '  żółty', '  pies', 'gęś', 'łoś i ryś', '  ćma', 'koń'];

function pressNamed(key: string) {
  if (key === 'Shift+Tab') press('Tab', { shiftKey: true });
  else if (key === 'Ctrl+Z') press('z', { ctrlKey: true });
  else press(key);
}

/** One walk; what was pressed is in the message of a failure. */
async function walk(seed: number) {
  const random = randomOf(seed);
  const { shell } = await openOutliner(NOTE);
  const row = random(NOTE.length);
  const screen = new Screen(NOTE, row);
  openBlock(row);
  const pressed: string[] = [];
  for (let i = 0; i < 40; i += 1) {
    // Backspace at the start is what joins: it is pressed there more often than by chance.
    const names = random(100) < 55 ? [LETTERS[random(LETTERS.length)]!] : [KEYS[random(KEYS.length)]!];
    if (names[0] === 'Home' && random(2) === 0) names.push('Backspace');
    // (Below the last block is the row for a new one, which is no part of this.)
    if (names[0] === 'ArrowDown' && screen.isLast) continue;
    // Letters and keys come in bursts, and answers in between.
    for (const key of names) {
      pressed.push(key);
      pressNamed(key);
      screen.press(key);
    }
    const [turns, answers] = [random(4), random(3)];
    if (turns === 0) await act(async () => {});
    for (let n = 0; turns === 1 && n < answers && shell.waiting.length > 0; n += 1) {
      pressed.push('…');
      await shell.answer(random(shell.waiting.length));
    }
  }
  // (A new block left empty is taken away again.)
  press('x');
  screen.press('x');
  await shell.settle();
  const what = `seed ${seed}: ${pressed.join(' ')}`;
  expect(shown(), what).toBe(screen.shown());
  await leave(shell);
  expect(await shell.note(), what).toEqual(screen.note());
  expect(toasts(), what).toEqual([]);
  closeOutliner();
}

// (More of them, once: `WALKS=2000 npx vitest run …`.)
const WALKS = Number(process.env.WALKS ?? 25);
const FROM = Number(process.env.WALK_FROM ?? 0);

/** A walk in which the shell refuses some commands: which keys did their work is not known then. */
async function walkRefused(seed: number) {
  const random = randomOf(seed);
  const { shell } = await openOutliner(NOTE);
  openBlock(random(NOTE.length));
  const before = Array.from(NOTE.join('').replaceAll(' ', ''));
  const typed: string[] = [];
  const pressed: string[] = [];
  shell.refuses = () => random(100) < 15;
  // (Not down: from the last block it goes to the row for a new one, which two Enters close.)
  const steps = ['Enter', 'Tab', 'Shift+Tab', 'Backspace', 'ArrowUp', 'End'];
  for (let i = 0; i < 40; i += 1) {
    const step = steps[random(steps.length)]!;
    if (random(100) < 55) {
      // (Each letter once in the walk, so that it can be told from any other.)
      typed.push(String.fromCodePoint(0x4e00 + typed.length));
      pressed.push(typed.at(-1)!);
      press(typed.at(-1)!);
    } else {
      // Backspace only where it takes no letter away.
      const keys = step === 'Backspace' ? ['Home', step] : [step];
      pressed.push(...keys);
      for (const key of keys) pressNamed(key);
    }
    if (random(3) === 0 && shell.waiting.length > 0) await shell.answer();
  }
  await shell.settle();
  shell.refuses = () => false;
  await leave(shell);
  const text = Array.from((await shell.note()).join('').replaceAll(' ', ''));
  const what = `seed ${seed}: ${pressed.join(' ')}`;
  expect(text.toSorted(), what).toEqual([...before, ...typed].toSorted());
  closeOutliner();
}

describe('a random walk over the keys, its answers late', () => {
  it('has every letter once, whatever the shell refuses', async () => {
    for (let seed = FROM; seed < FROM + WALKS; seed += 1) await walkRefused(seed);
  }, 600_000);


  it('leaves the note as the keys would have left it one at a time', async () => {
    for (let seed = FROM; seed < FROM + WALKS; seed += 1) await walk(seed);
  }, 600_000);
});
