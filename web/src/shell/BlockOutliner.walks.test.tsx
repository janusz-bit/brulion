import { act, fireEvent } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import type { EditorBlock } from '@/rpc';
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
} from '@/test/outlinerShell';
import { flushActiveEdits, saveOpenFields, unsavedTexts } from './draftFlush';

/**
 * Random keys in the outliner while the shell's answers are late, refused or never come, and others
 * change the note. More of them, once: `WALKS=2000 WALK_FROM=0 npx vitest run …`.
 */

const toasts = () => useAppStore.getState().toasts.map((toast) => toast.message);

afterEach(closeOutliner);

/** The caret leaves the outline, and every answer comes. */
async function leave(shell: Awaited<ReturnType<typeof openOutliner>>['shell']) {
  if (activeField()) fireEvent.blur(activeField()!);
  await shell.settle();
}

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

const WALKS = Number(process.env.WALKS ?? 10);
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

const NEXT_NOTE = ['beta', '  gamma', 'delta', 'epsilon', 'zeta'];

/** What besides the keys happens in a walk. */
interface Around {
  /** The shell refuses for a while, several times. */
  refuses?: boolean;
  /** Somebody else changes the notes: another program, a split pane, another window. */
  others?: boolean;
  /** From some moment on the shell answers nothing more about one of the pages. */
  hangs?: boolean;
}

/** Typed on both pages again and again: it cannot be told which one it was. */
const SAME = '☀';

const lettersOf = (text: string) => Array.from(text.replace(/[^\u4e00-\u9fff]/g, ''));
/** Those that somebody else wrote. */
const othersLettersOf = (text: string) => Array.from(text.replace(/[^\uac00-\ud7a3]/g, ''));

/**
 * A walk that leaves the block while keys wait (for another one, for the "add a block" row, for
 * another page whose blocks are called the same, and back), types marks that the note reads, and saves
 * from outside at any moment. Where each key had to go is not known then, but every letter is
 * somewhere: in one of the notes, once, or — when it was not taken — in a message, or named among the
 * texts that are not saved.
 */
async function walkAbout(seed: number, { refuses, others, hangs }: Around = {}) {
  const random = randomOf(seed);
  const { shell, unmount } = await openOutliner(NOTE, NEXT_NOTE);
  shell.readsMarks = true;
  let page = PAGE;
  let isRefusing = false;
  shell.refuses = () => isRefusing;
  let isQuick = false;
  shell.holds = () => !isQuick;
  const hung = random(2) === 0 ? PAGE : NEXT_PAGE;
  const hangsAt = hangs ? random(30) : Infinity;
  const typed: string[] = [];
  const written: string[] = [];
  const takenAway = new Set<string>();
  const pressed: string[] = [];
  const steps =
    'Enter Enter Tab Shift+Tab Home+Backspace ArrowUp ArrowDown End Alt+Up Alt+Down Ctrl+Enter [[Lek+Enter TODO /todo /todo paste pair format caret'.split(
      ' ',
    );
  let links = 0;
  let commands = 0;
  let same = 0;
  const nextLetter = () => {
    typed.push(String.fromCodePoint(0x4e00 + typed.length));
    return typed.at(-1)!;
  };
  // (As in a browser: what the key starts goes on before React draws what it changed.)
  const pressAtOnce = (key: string) => act(async () => press(key));
  const click = () => {
    const row = document.querySelector('[data-testid="outliner-append-trigger"]');
    if (row && random(4) === 0) {
      pressed.push('[row]');
      if (activeField()) fireEvent.blur(activeField()!);
      fireEvent.click(document.querySelector('[data-testid="outliner-append-trigger"]') ?? row);
      return;
    }
    const blocks = document.querySelectorAll('[data-block-id]').length;
    const at = random(blocks);
    pressed.push(`[block ${at}]`);
    openBlock(at);
  };
  const somebodyElse = async () => {
    const on = random(3) === 0 ? (page === PAGE ? NEXT_PAGE : PAGE) : page;
    const letter = String.fromCodePoint(0xac00 + written.length);
    const [what, place, isAtStart] = [random(5), random(100), random(2) === 0];
    await shell.elsewhere((blocks: EditorBlock[]) => {
      const block = blocks[place % blocks.length]!;
      const at = blocks.indexOf(block);
      if (what === 0 && blocks.length > 2) {
        for (const gone of [...lettersOf(block.text), ...othersLettersOf(block.text)]) takenAway.add(gone);
        pressed.push(`{takes ${at} away: ${block.text}}`);
        return { type: 'deleteBlock', blockId: block.id };
      }
      written.push(letter);
      if (what === 1) {
        pressed.push(`{puts ${letter} after ${at}}`);
        return { type: 'insertBlockAfter', afterBlockId: block.id, text: letter };
      }
      pressed.push(`{writes ${letter} into ${at}: ${block.text}}`);
      const text = isAtStart ? `${letter}${block.text}` : `${block.text}${letter}`;
      return { type: 'updateBlock', blockId: block.id, text };
    }, on);
  };
  click();
  for (let i = 0; i < 40; i += 1) {
    if (i === hangsAt) {
      pressed.push(`<${hung} hangs>`);
      shell.hangs = (_command, pageId) => pageId === hung;
    }
    const chance = random(100);
    if (!activeField() || chance < 6) {
      click();
    } else if (chance < 10) {
      page = page === PAGE ? NEXT_PAGE : PAGE;
      pressed.push(`[${page}]`);
      await showPage(page);
    } else if (chance < 20) {
      const isHome = random(2) === 0;
      pressed.push(isHome ? '[home]' : '[lock]');
      act(() => void (isHome ? saveOpenFields() : flushActiveEdits()));
    } else if (chance < 28) {
      // A letter composed: no key of the editor's comes before its end, but answers and saves do.
      const letter = String.fromCodePoint(0x4e00 + typed.length);
      typed.push(letter);
      pressed.push(`(${letter}`);
      const field = activeField()!;
      compose(letter);
      if (random(3) === 0) await shell.answer();
      if (random(4) === 0) {
        pressed.push('[home]');
        act(() => void saveOpenFields());
      }
      // (The view may be closed before that.)
      if (random(6) === 0 && i === 39) continue;
      if (random(3) === 0) await shell.answer();
      pressed.push(')');
      fireEvent.compositionEnd(field, { data: letter });
    } else if (chance < 32) {
      pressed.push(SAME);
      same += 1;
      press(SAME);
    } else if (chance < 65) {
      typed.push(String.fromCodePoint(0x4e00 + typed.length));
      pressed.push(typed.at(-1)!);
      press(typed.at(-1)!);
    } else {
      const step = steps[random(steps.length)]!;
      pressed.push(step);
      if (step === 'Home+Backspace') ['Home', 'Backspace'].forEach((key) => press(key));
      else if (step.startsWith('Alt+')) press(`Arrow${step.slice(4)}`, { altKey: true });
      else if (step === 'Ctrl+Enter') press('Enter', { ctrlKey: true });
      else if (step === 'TODO') {
        press('Home');
        type('TODO ');
      } else if (step.startsWith('[[')) {
        // (A suggestion is taken when the list is open; else the letters stay and Enter is one.)
        links += 1;
        type('[[Lek');
        await pressAtOnce('Enter');
      } else if (step === '/todo') {
        type(' /todo');
        // (No list is open while the keys wait, and in a link begun it is that one's: the letters stay.)
        const { value, selectionStart: at } = activeField()!;
        const isInLink = value.lastIndexOf('[[', at) > value.lastIndexOf(']]', at - 1);
        const isOpen = !isInLink && document.querySelector('[role="option"]') !== null;
        if (isOpen) await pressAtOnce('Enter');
        else commands += 1;
      } else if (step === 'paste') {
        const letter = nextLetter();
        pressed.push(letter);
        const as = { 'text/plain': letter, 'text/html': `<b>${letter}</b>` };
        const getData = (kind: string) => as[kind as keyof typeof as] ?? '';
        const clipboardData = { getData, types: Object.keys(as), items: [], files: [] };
        if (fireEvent.paste(activeField()!, { clipboardData })) press(letter);
      } else if (step === 'caret') {
        // (A click into the field that is open.)
        const field = activeField()!;
        // (Behind a letter of the walk's own: a link is counted as it stands.)
        const places = Array.from(field.value, (letter, i) => (/[☀\u4e00-\u9fff]/.test(letter) ? i + 1 : 0));
        const at = places[random(places.length)] ?? 0;
        field.setSelectionRange(at, at);
        fireEvent.click(field);
      } else if (step === 'pair') {
        await pressAtOnce('(');
        // (Somebody else may have taken the block away by then, and its field.)
        if (!activeField()) continue;
        pressed.push(nextLetter());
        press(typed.at(-1)!);
      } else if (step === 'format') {
        const field = activeField()!;
        act(() => field.setSelectionRange(0, field.value.length));
        fireEvent.select(field);
        const bold = document.querySelector('[data-testid="selection-toolbar-bold"]');
        if (bold) fireEvent.click(bold);
        // (What is selected still would give way to a letter composed next.)
        const { length } = field.value;
        act(() => field.setSelectionRange(length, length));
      } else pressNamed(step);
    }
    if (refuses && random(8) === 0) {
      isRefusing = !isRefusing;
      pressed.push(isRefusing ? '<refuses>' : '<takes>');
    }
    if (random(10) === 0) {
      isQuick = !isQuick;
      pressed.push(isQuick ? '<answers at once>' : '<answers late>');
    }
    if (others && random(5) === 0) await somebodyElse();
    const turns = random(4);
    if (turns === 0) await act(async () => {});
    for (let n = random(3); turns === 1 && n > 0 && shell.waiting.length > 0; n -= 1) {
      pressed.push('…');
      await shell.answer();
    }
  }
  if (random(2) === 0) {
    pressed.push('[closed]');
    unmount();
  }
  await shell.settle();
  isRefusing = false;
  if (activeField()) fireEvent.blur(activeField()!);
  unmount();
  await shell.settle();
  const what = `seed ${seed}: ${pressed.join(' ')}`;
  const notes = [...(await shell.note()), ...(await shell.note(NEXT_PAGE))].join('');
  const messages = toasts().join(' ');
  const isKeptBeside = messages.includes('is in a block of its own');
  const found = lettersOf(notes);
  const named = new Set([...lettersOf(messages), ...lettersOf(unsavedTexts().join(''))]);
  const isThere = (letter: string) => found.includes(letter) || named.has(letter) || takenAway.has(letter);
  expect(typed.filter((letter) => !isThere(letter)), what).toEqual([]);
  if (!hangs) expect(unsavedTexts(), what).toEqual([]);
  // (A text kept beside its block holds what that had before, too. Unanswered, that is not told.)
  if (!isKeptBeside && !(others && hangs)) expect(found.toSorted(), what).toEqual(Array.from(new Set(found)).toSorted());
  // What somebody else wrote is there, whatever was typed over it.
  const theirs = new Set(othersLettersOf(notes));
  expect(written.filter((letter) => !theirs.has(letter) && !takenAway.has(letter)), what).toEqual([]);
  if (others) return closeOutliner();
  expect(isKeptBeside, what).toBe(false);
  if (hangs) return closeOutliner();
  if (!refuses) expect(toasts(), what).toEqual([]);
  // (The list opened again on what was left of one may offer a day's page.)
  const link = /\[\[(?:Lek(?:tury i szkice)?|\p{L}+, \d+ \p{L}+ \d{4})/gu;
  const sorted = (text: string) =>
    Array.from(
      text
        .replace(/[☀\u4e00-\u9fff]/g, '')
        .replace(link, '')
        .replaceAll('/todo', '')
        // (A date may have been typed into.)
        .replace(/TODO|✅|2026-12-2[45]/g, '')
        .replace(/[\s[\]()*]/g, ''),
    ).toSorted();
  expect(sorted(notes), what).toEqual(sorted([...NOTE, ...NEXT_NOTE].join('')));
  const kept = notes.match(link)?.length ?? 0;
  expect(kept, what).toBeLessThanOrEqual(links);
  expect(notes.split('/todo').length - 1, what).toBeLessThanOrEqual(commands);
  const suns = notes.split(SAME).length - 1;
  expect(suns, what).toBeLessThanOrEqual(same);
  if (toasts().length === 0) expect([kept, suns], what).toEqual([links, same]);
  closeOutliner();
}

describe('a random walk over the keys, its answers late', () => {
  const each = async (walkOne: (seed: number) => Promise<void>) => {
    for (let seed = FROM; seed < FROM + WALKS; seed += 1) await walkOne(seed);
  };

  it.each([
    ['blocks and pages are left and saves come at any moment', {}],
    ['the shell refuses for a while too', { refuses: true }],
    ['others change the notes too', { others: true }],
    ['the shell stops answering about one of them', { hangs: true }],
    ['all of that happens', { refuses: true, others: true, hangs: true }],
  ])('leaves every letter in a note or named when %s', async (_name, around) => {
    await each((seed) => walkAbout(seed, around));
  }, 600_000);

  it('has every letter once, whatever the shell refuses', async () => {
    await each(walkRefused);
  }, 600_000);

  it('leaves the note as the keys would have left it one at a time', async () => {
    await each(walk);
  }, 600_000);
});
