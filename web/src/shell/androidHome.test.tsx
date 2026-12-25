import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import type { ReactElement } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type EditorCommand,
  type RichBaseBlock,
  type RichTableBlock,
  RpcCallError,
  type RpcMethodName,
  type RpcTransport,
  type TableOp,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { BaseBlockRenderer } from '@/views/BasesView';
import { AndroidPlatformBridge } from './AndroidPlatformBridge';
import { draftSave, flushActiveEdits } from './draftFlush';
import { InteractiveTableBlock } from './InteractiveTableBlock';
import { requestMobileBlockTarget } from './mobileBlockTarget';
import { FrontmatterEditor, TypedPropertyRow } from './TypedPropertyRow';

/**
 * The Android app left with Home while something is typed: Android may end the process without
 * another word, or the person comes back to the field as it was. So what is typed is in the note at
 * `visibilitychange`, once, and its field stays open with its text and its caret.
 */

const PAGE = 'page-nocny2';
const BLOCK = 'p-n2-3';
const NOTE = [
  '---',
  'stan: otwarte',
  'budżet: 12',
  '---',
  '# Notatka',
  '',
  '- Pierwsza linia',
  '',
].join('\n');

type Field = HTMLInputElement | HTMLTextAreaElement;
interface Call {
  method: RpcMethodName;
  params: Record<string, unknown>;
}

const state = useAppStore.getState;

/** The app as on Android, with every call to the shell written down. */
async function startApp() {
  const base = createMockTransport({ language: 'en', platform: 'android' });
  const calls: Call[] = [];
  /** How many of the next calls of a method fail before they reach the notebook. */
  const failing = new Map<RpcMethodName, number>();
  const transport: RpcTransport = {
    ...base,
    call: (async (method: RpcMethodName, params: Record<string, unknown>) => {
      calls.push({ method, params });
      const left = failing.get(method) ?? 0;
      if (left > 0) {
        failing.set(method, left - 1);
        throw new Error('dysk pełny');
      }
      return base.call(method, params as never);
    }) as RpcTransport['call'],
  };
  render(<App client={new BrulionClient(transport)} />);
  await screen.findByTestId('journal-view');
  const sent = (method: RpcMethodName) =>
    calls.filter((call) => call.method === method).map((call) => call.params);
  return {
    base,
    calls,
    failing,
    sent,
    commands: () =>
      sent('editor.command')
        .map((params) => params.command as EditorCommand)
        .filter((command) => !['toggleBlockFold', 'setMode'].includes(command.type)),
    onDisk: async (pageId = PAGE) => base.call('page.read', { pageId }),
  };
}

async function openPage(pageId = PAGE) {
  await act(async () => {
    await state().openPage(pageId);
  });
  return screen.findByTestId('page-view');
}

function setVisible(visible: boolean) {
  Object.defineProperty(document, 'visibilityState', {
    configurable: true,
    value: visible ? 'visible' : 'hidden',
  });
  document.dispatchEvent(new Event('visibilitychange'));
}

const settle = () =>
  act(async () => {
    for (let i = 0; i < 3; i += 1) await new Promise((resolve) => setTimeout(resolve, 5));
  });

/** Home, and the time the saves need. */
async function goHome() {
  act(() => setVisible(false));
  await settle();
}

async function comeBack() {
  act(() => setVisible(true));
  await settle();
}

/** Types into the field that has the focus, with the caret left at `caret`. */
function typeInto(field: Field, text: string, caret = text.length) {
  act(() => field.focus());
  fireEvent.change(field, { target: { value: text } });
  act(() => field.setSelectionRange(caret, caret));
  fireEvent.select(field);
}

/** The field is the one it was, with the focus, its text and its caret. */
function expectOpen(field: Field, text: string, caret = text.length) {
  expect(field.isConnected).toBe(true);
  expect(document.activeElement).toBe(field);
  expect(field.value).toBe(text);
  if (field.type !== 'date') expect([field.selectionStart, field.selectionEnd]).toEqual([caret, caret]);
}

/** What the page writes into `field` itself from now on: any of it would cut a composition. */
function watchWrites(field: Field) {
  const writes: string[] = [];
  const own = Object.getOwnPropertyDescriptor(field, 'value');
  const { get, set } =
    own ?? Object.getOwnPropertyDescriptor(Object.getPrototypeOf(field) as object, 'value')!;
  Object.defineProperty(field, 'value', {
    configurable: true,
    get() {
      return get!.call(field) as string;
    },
    set(value: string) {
      writes.push(value);
      set!.call(field, value);
    },
  });
  const select = vi.spyOn(field, 'setSelectionRange');
  return () => [...writes, ...select.mock.calls.map((call) => `caret ${call.join('–')}`)];
}

function openBlock(blockId: string): HTMLTextAreaElement {
  const row = document.querySelector<HTMLElement>(`[data-block-id="${blockId}"]`)!;
  fireEvent.click(row.querySelector<HTMLElement>('.block-content')!);
  return document.querySelector<HTMLTextAreaElement>(`textarea[data-block-input="${blockId}"]`)!;
}

function openRow(within_: ParentNode = document): HTMLTextAreaElement {
  fireEvent.click(within_.querySelector('[data-testid="outliner-append-trigger"]')!);
  return within_.querySelector<HTMLTextAreaElement>('[data-testid="outliner-append-input"]')!;
}

/** The next `editor.command` is carried out, and answered only by the function this returns. */
function holdAnswer({ base }: Awaited<ReturnType<typeof startApp>>) {
  const { call } = base;
  let answer = () => {};
  const held = new Promise<void>((resolve) => (answer = resolve));
  base.call = (async (method: RpcMethodName, params: never) => {
    if (method === 'editor.command') base.call = call;
    const outcome = call.call(base, method, params).then(
      (value) => ({ value }),
      (error: unknown) => ({ error }),
    );
    if (method === 'editor.command') await held;
    const done = (await outcome) as { value: unknown } | { error: Error };
    if ('error' in done) throw done.error;
    return done.value;
  }) as typeof base.call;
  return async () => {
    answer();
    await settle();
  };
}

/** What is read again after a save (the lists beside the note) gets no answer from now on. */
function holdLists({ base }: Awaited<ReturnType<typeof startApp>>) {
  const call = base.call.bind(base);
  base.call = ((method: RpcMethodName, params: never) =>
    method === 'tasks.list' ? new Promise(() => {}) : call(method, params)) as typeof call;
}

/** The text of a block typed as `text`: a marker before it is the block's own. */
const reads = (text: string) => text.replace(/^(?:(?:[-*]|1\.) )?(?:(?:TODO|\[ \]) )?/, '');

/**
 * As the shell does and the mock does not: a marker typed before a block's text is the block's own,
 * and an editor's next text (`baseText`) replaces the one it saved last, also where the note reads
 * that another way or holds it beside the block. (What becomes of the markers themselves is the
 * shell's: `a_text_saved_while_its_editor_stays_open_leaves_no_marker_behind`, editor.rs.)
 */
function readMarkers({ base }: Awaited<ReturnType<typeof startApp>>) {
  const call = base.call.bind(base) as (method: string, params: unknown) => Promise<unknown>;
  const typed = new Map<string, { text: string; holder: string }>();
  base.call = (async (method: RpcMethodName, params: { command?: EditorCommand }) => {
    const { command } = params;
    const isTyped = command?.type === 'updateBlock' || command?.type === 'appendBlock';
    if (method !== 'editor.command' || !isTyped) return call(method, params);
    const sent: EditorCommand = { ...command, text: reads(command.text) };
    const last = command.type === 'updateBlock' ? typed.get(command.blockId) : undefined;
    const goesOn = last && command.type === 'updateBlock' && command.baseText === last.text;
    if (goesOn && sent.type === 'updateBlock') {
      sent.blockId = last.holder;
      sent.baseText = reads(last.text);
    }
    const answer = (await call(method, { ...params, command: sent })) as {
      focus?: { blockId: string };
      draftKeptAs?: string;
    };
    const blockId = command.type === 'updateBlock' ? command.blockId : answer.focus!.blockId;
    const holder = answer.draftKeptAs ?? (goesOn ? last.holder : blockId);
    typed.set(blockId, { text: command.text, holder });
    return holder === blockId ? answer : { ...answer, draftKeptAs: holder };
  }) as typeof base.call;
}

beforeEach(() => {
  window.localStorage.clear();
  state().dispose();
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
  window.dispatchEvent(new Event('resize'));
});

afterEach(() => {
  cleanup();
  Reflect.deleteProperty(document, 'visibilityState');
  state().dispose();
  vi.restoreAllMocks();
});

describe('a block left open with Home', () => {
  const TYPED = 'Zażółć gęślą jaźń ';

  it('is in the note, and stays open as it was; Home again and a blur write nothing more', async () => {
    const { commands, onDisk } = await startApp();
    await openPage();
    const input = openBlock(BLOCK);
    typeInto(input, TYPED, 6);
    await goHome();
    expect((await onDisk()).blocks.find((b) => b.id === BLOCK)?.text).toBe(TYPED);
    expectOpen(input, TYPED, 6);
    await comeBack();
    await goHome();
    await comeBack();
    expectOpen(input, TYPED, 6);
    fireEvent.blur(input);
    await settle();
    expect(commands()).toHaveLength(1);
    expect(state().toasts).toEqual([]);
  });

  it('is in the journal', async () => {
    const { commands } = await startApp();
    const row = document.querySelector<HTMLElement>('[data-testid="journal-view"] [data-block-id]')!;
    const input = openBlock(row.dataset.blockId!);
    typeInto(input, TYPED);
    await goHome();
    expect(commands()).toMatchObject([{ type: 'updateBlock', text: TYPED }]);
    expectOpen(input, TYPED);
  });

  it('is typed on from the text saved', async () => {
    const { commands, onDisk } = await startApp();
    await openPage();
    const input = openBlock(BLOCK);
    typeInto(input, TYPED);
    await goHome();
    await comeBack();
    typeInto(input, `${TYPED}i żółw`);
    fireEvent.blur(input);
    await settle();
    expect(commands()[1]).toEqual({
      type: 'updateBlock',
      blockId: BLOCK,
      text: `${TYPED}i żółw`,
      baseText: TYPED,
    });
    expect((await onDisk()).blocks.map((b) => b.text)).not.toContain(TYPED);
  });

  it('does not touch a composition', async () => {
    const { commands } = await startApp();
    await openPage();
    const input = openBlock(BLOCK);
    act(() => input.focus());
    fireEvent.compositionStart(input);
    fireEvent.change(input, { target: { value: 'zażó' } });
    const writes = watchWrites(input);
    await goHome();
    await comeBack();
    expect(writes()).toEqual([]);
    expectOpen(input, 'zażó');
    fireEvent.change(input, { target: { value: 'zażółć' } });
    fireEvent.compositionEnd(input, { data: 'zażółć' });
    fireEvent.blur(input);
    await settle();
    expect(commands().map((command) => (command as { text: string }).text)).toEqual([
      'zażó',
      'zażółć',
    ]);
  });

  it('is a draft again when it could not be saved', async () => {
    const { commands, failing, onDisk } = await startApp();
    await openPage();
    const input = openBlock(BLOCK);
    typeInto(input, TYPED, 3);
    failing.set('editor.command', 1);
    await goHome();
    expectOpen(input, TYPED, 3);
    await comeBack();
    fireEvent.blur(input);
    await settle();
    expect(commands()).toHaveLength(2);
    expect((await onDisk()).blocks.find((b) => b.id === BLOCK)?.text).toBe(TYPED);
  });

  it('is handed over when its page is closed before the save fails', async () => {
    const app = await startApp();
    await openPage();
    typeInto(openBlock(BLOCK), TYPED);
    const call = app.base.call.bind(app.base);
    app.base.call = (async (method: RpcMethodName, params: never) => {
      if (method === 'editor.command') throw new Error('dysk pełny');
      return call(method, params);
    }) as typeof app.base.call;
    const answer = holdAnswer(app);
    act(() => setVisible(false));
    await openPage('page-tauri');
    expect(state().toasts).toEqual([]);
    await answer();
    expect(state().toasts).toContainEqual(
      expect.objectContaining({ message: expect.stringContaining(TYPED) as string }),
    );
  });

  it('goes on beside a block another program changed, with what is typed meanwhile', async () => {
    const app = await startApp();
    readMarkers(app);
    await openPage();
    const input = openBlock(BLOCK);
    typeInto(input, 'Moje — żół');
    const call = app.base.call.bind(app.base);
    const command = { type: 'updateBlock', blockId: BLOCK, text: 'Cudze' } as const;
    // (The page does not know of it yet.)
    await call('editor.command', { pageId: PAGE, command });
    const answer = holdAnswer(app);
    await goHome();
    await comeBack();
    typeInto(input, 'Moje — żółty', 4);
    await answer();
    expectOpen(input, 'Moje — żółty', 4);
    fireEvent.blur(input);
    await settle();
    expect(app.commands()[1]).toMatchObject({ text: 'Moje — żółty', baseText: 'Moje — żół' });
    const texts = (await app.onDisk()).blocks.map((b) => b.text);
    expect(texts.filter((text) => /^(Moje|Cudze)/.test(text))).toEqual(['Cudze', 'Moje — żółty']);
    expect(state().toasts.map((toast) => toast.id)).toEqual(['draft-kept-beside']);
  });

  describe('that the note reads another way', () => {
    const start = async () => {
      const app = await startApp();
      readMarkers(app);
      await openPage();
      return app;
    };

    it('keeps what was typed until the block is left, and writes it once', async () => {
      const { commands } = await start();
      const input = openBlock(BLOCK);
      typeInto(input, 'TODO kup mleko', 9);
      await goHome();
      await comeBack();
      await goHome();
      expectOpen(input, 'TODO kup mleko', 9);
      fireEvent.blur(input);
      await settle();
      await comeBack();
      expect(commands()).toHaveLength(1);
      expect(openBlock(BLOCK)).toHaveValue('kup mleko');
    });

    it.each(['- ', '- [ ] ', '1. ', '* ', 'TODO ', '[ ] '])(
      'is typed on from the text that was typed (%j)',
      async (marker) => {
        const { commands, onDisk } = await start();
        const input = openBlock(BLOCK);
        typeInto(input, `${marker}kup mleko`);
        await goHome();
        await comeBack();
        expectOpen(input, `${marker}kup mleko`);
        typeInto(input, `${marker}kup mleko i żur`);
        await goHome();
        await comeBack();
        expectOpen(input, `${marker}kup mleko i żur`);
        fireEvent.blur(input);
        await settle();
        // (The shell weighs the marker against the one typed before, so it is not there twice.)
        expect(commands()).toMatchObject([
          { text: `${marker}kup mleko` },
          { text: `${marker}kup mleko i żur`, baseText: `${marker}kup mleko` },
        ]);
        expect(state().toasts).toEqual([]);
        expect((await onDisk()).blocks.map((b) => b.text)).toContain('kup mleko i żur');
        expect(openBlock(BLOCK)).toHaveValue('kup mleko i żur');
      },
    );

    const leave: Array<[string, (input: HTMLTextAreaElement) => void]> = [
      ['a blur', (input) => fireEvent.blur(input)],
      ['another page', () => void state().openPage('page-tauri')],
      ['Home', () => setVisible(false)],
      ['a flush of the view', () => void flushActiveEdits()],
      ['Enter', (input) => fireEvent.keyDown(input, { key: 'Enter' })],
    ];
    it.each(leave)('loses its marker when that is deleted, left by %s', async (_name, go) => {
      const { commands } = await start();
      const input = openBlock(BLOCK);
      typeInto(input, 'TODO kup żur');
      await goHome();
      await comeBack();
      // What is left is what the note reads already, the mark apart.
      typeInto(input, 'kup żur');
      await act(async () => go(input));
      await settle();
      expect(commands().slice(0, 2)).toEqual([
        expect.objectContaining({ type: 'updateBlock', text: 'TODO kup żur' }),
        { type: 'updateBlock', blockId: BLOCK, text: 'kup żur', baseText: 'TODO kup żur' },
      ]);
      expect(commands().slice(2).map((command) => command.type)).not.toContain('updateBlock');
      expect(state().toasts).toEqual([]);
    });

    it.each([
      ['its marker deleted', 'kup żur'],
      ['the text it had', null],
    ])('keeps %s while Home is still saving', async (_name, then) => {
      const app = await start();
      const input = openBlock(BLOCK);
      const text = then ?? input.value;
      typeInto(input, 'TODO kup żur');
      const answer = holdAnswer(app);
      await goHome();
      await comeBack();
      typeInto(input, text, 2);
      await answer();
      expectOpen(input, text, 2);
      fireEvent.blur(input);
      await settle();
      expect(app.commands()).toMatchObject([
        { text: 'TODO kup żur' },
        { text, baseText: 'TODO kup żur' },
      ]);
    });

    it('is shown as the note reads it by a step taken before Home saved it', async () => {
      const app = await start();
      const input = openBlock(BLOCK);
      typeInto(input, 'TODO kup żur');
      const answer = holdAnswer(app);
      await goHome();
      await comeBack();
      // (Ctrl+Enter: the save on its way is the one it waits for.)
      fireEvent.keyDown(input, { key: 'Enter', ctrlKey: true });
      await answer();
      expect(input).toHaveValue('kup żur');
      fireEvent.blur(input);
      await settle();
      expect(app.commands().map((command) => command.type)).toEqual(['updateBlock', 'toggleBlockTask']);
      expect(state().toasts).toEqual([]);
    });

    it('gets its marker again when that is typed anew', async () => {
      const { commands } = await start();
      let input = openBlock(BLOCK);
      typeInto(input, 'TODO kup żur');
      await goHome();
      await comeBack();
      fireEvent.blur(input);
      await settle();
      input = openBlock(BLOCK);
      expect(input).toHaveValue('kup żur');
      typeInto(input, 'TODO kup żur');
      await act(async () => {
        await state().openPage('page-tauri');
      });
      await settle();
      expect(commands()).toMatchObject([
        { text: 'TODO kup żur' },
        { text: 'TODO kup żur', baseText: 'kup żur' },
      ]);
    });

    it('is not marked twice by the list button of the keyboard bar', async () => {
      const { commands } = await start();
      const input = openBlock(BLOCK);
      typeInto(input, '- [ ] kup żur');
      await goHome();
      await comeBack();
      await act(async () => {
        await requestMobileBlockTarget(input)!.cycleList(input.value);
      });
      // (Its second command asks for the note as it is, and must change nothing.)
      const [first, ...more] = commands().filter((command) => command.type === 'updateBlock');
      expect(first).toMatchObject({ text: '- [ ] kup żur' });
      expect(more.length).toBeGreaterThan(0);
      for (const command of more) {
        expect(command).toMatchObject({ text: '- [ ] kup żur', baseText: '- [ ] kup żur' });
      }
    });

    it('shows the text of the note when it is left before the answer', async () => {
      await start();
      const input = openBlock(BLOCK);
      typeInto(input, 'TODO kup mleko');
      act(() => {
        setVisible(false);
        fireEvent.blur(input);
      });
      await settle();
      await comeBack();
      expect(openBlock(BLOCK)).toHaveValue('kup mleko');
    });
  });
});

describe('the "add a block" row left open with Home', () => {
  const TYPED = 'Nowy wiersz — żółw';
  const texts = async (app: Awaited<ReturnType<typeof startApp>>) =>
    (await app.onDisk()).blocks.map((b) => b.text);
  const listed = () =>
    Array.from(document.querySelectorAll<HTMLElement>('[data-testid="page-view"] [data-block-id]'))
      .map((row) => row.textContent)
      .filter((text) => text?.includes('Nowy wiersz'));

  it('is one block of the note after two Homes and a blur', async () => {
    const app = await startApp();
    await openPage();
    const row = openRow();
    typeInto(row, TYPED, 4);
    await goHome();
    expect((await texts(app)).filter((text) => text === TYPED)).toHaveLength(1);
    expectOpen(row, TYPED, 4);
    // The row stands for its block: the text is not there twice.
    expect(listed()).toEqual([]);
    await comeBack();
    await goHome();
    await comeBack();
    expectOpen(row, TYPED, 4);
    fireEvent.blur(row);
    await settle();
    expect(app.commands()).toHaveLength(1);
    expect((await texts(app)).filter((text) => text === TYPED)).toHaveLength(1);
    expect(listed()).toHaveLength(1);
  });

  it('is one block when it is left before the answer', async () => {
    const app = await startApp();
    await openPage();
    const row = openRow();
    typeInto(row, TYPED);
    act(() => {
      setVisible(false);
      fireEvent.blur(row);
    });
    await settle();
    expect(app.commands()).toHaveLength(1);
    expect(listed()).toHaveLength(1);
  });

  const leave: Array<[string, (row: HTMLTextAreaElement) => void]> = [
    ['a blur', (row) => fireEvent.blur(row)],
    ['Enter', (row) => fireEvent.keyDown(row, { key: 'Enter' })],
    ['a click into a block', () => void openBlock(BLOCK)],
    ['another page', () => void state().openPage('page-tauri')],
    ['Home', () => setVisible(false)],
  ];
  it.each(leave)('is the same block when it was typed on and left by %s', async (_name, go) => {
    const app = await startApp();
    await openPage();
    const before = await texts(app);
    const row = openRow();
    typeInto(row, TYPED);
    await goHome();
    await comeBack();
    typeInto(row, `${TYPED} i źdźbło`);
    await act(async () => go(row));
    await settle();
    expect(app.commands().map((command) => command.type)).toEqual(['appendBlock', 'updateBlock']);
    expect(await texts(app)).toEqual([...before, `${TYPED} i źdźbło`]);
  });

  it('is saved by the next Home also while the lists beside the note wait for their answers', async () => {
    const app = await startApp();
    await openPage();
    const before = await texts(app);
    const row = openRow();
    typeInto(row, TYPED);
    holdLists(app);
    await goHome();
    // The row stands for its block as soon as the note has it.
    expect(listed()).toEqual([]);
    await comeBack();
    typeInto(row, `${TYPED} i źdźbło`);
    await goHome();
    expect(app.commands().map((command) => command.type)).toEqual(['appendBlock', 'updateBlock']);
    expect(await texts(app)).toEqual([...before, `${TYPED} i źdźbło`]);
    expectOpen(row, `${TYPED} i źdźbło`);
  });

  it('takes its block away when it was emptied', async () => {
    const app = await startApp();
    await openPage();
    const before = await texts(app);
    const row = openRow();
    typeInto(row, TYPED);
    await goHome();
    await comeBack();
    typeInto(row, '');
    fireEvent.keyDown(row, { key: 'Backspace' });
    await settle();
    expect(await texts(app)).toEqual(before);
  });

  it('goes where it was moved to after that', async () => {
    const app = await startApp();
    await openPage();
    const row = openRow();
    typeInto(row, TYPED);
    await goHome();
    await comeBack();
    fireEvent.keyDown(row, { key: 'Tab' });
    fireEvent.blur(row);
    await settle();
    const { blocks } = await app.onDisk();
    expect(blocks.filter((b) => b.text === TYPED).map((b) => b.indent)).toEqual([1]);
  });

  it('is added anew when another program took its block away', async () => {
    const app = await startApp();
    await openPage();
    const row = openRow();
    typeInto(row, TYPED);
    await goHome();
    const blockId = (await app.onDisk()).blocks.at(-1)!.id;
    const call = app.base.call.bind(app.base);
    await act(async () => {
      await call('editor.command', { pageId: PAGE, command: { type: 'deleteBlock', blockId } });
    });
    // As the shell answers; the mock takes a missing block for nothing to do.
    app.base.call = (async (method: RpcMethodName, params: { command?: EditorCommand }) => {
      if (params.command?.type === 'updateBlock' && params.command.blockId === blockId) {
        throw Object.assign(new Error('Block not found'), { code: 'not_found' });
      }
      return call(method, params as never);
    }) as typeof app.base.call;
    await comeBack();
    typeInto(row, `${TYPED}!`);
    fireEvent.blur(row);
    await settle();
    expect((await texts(app)).filter((text) => text.startsWith(TYPED))).toEqual([`${TYPED}!`]);
    expect(state().toasts).toEqual([]);
  });

  it('is a draft again when it could not be added', async () => {
    const app = await startApp();
    await openPage();
    const row = openRow();
    typeInto(row, TYPED, 4);
    app.failing.set('editor.command', 1);
    await goHome();
    expectOpen(row, TYPED, 4);
    fireEvent.blur(row);
    await settle();
    expect((await texts(app)).filter((text) => text === TYPED)).toHaveLength(1);
  });

  it.each(['- ', '- [ ] ', '1. ', 'TODO '])(
    'is typed on from the text that was typed (%j)',
    async (marker) => {
      const app = await startApp();
      readMarkers(app);
      await openPage();
      const before = await texts(app);
      const row = openRow();
      typeInto(row, `${marker}kup żur`);
      await goHome();
      await comeBack();
      typeInto(row, `${marker}kup żur i ser`);
      await goHome();
      await comeBack();
      expectOpen(row, `${marker}kup żur i ser`);
      // The marker deleted: the block has the same text, and is not what was typed.
      typeInto(row, 'kup żur i ser');
      fireEvent.blur(row);
      await settle();
      expect(app.commands()).toMatchObject([
        { type: 'appendBlock', text: `${marker}kup żur` },
        { text: `${marker}kup żur i ser`, baseText: `${marker}kup żur` },
        { text: 'kup żur i ser', baseText: `${marker}kup żur i ser` },
      ]);
      expect(await texts(app)).toEqual([...before, 'kup żur i ser']);
      expect(state().toasts).toEqual([]);
    },
  );

  const giveBack: Array<[string, (row: HTMLTextAreaElement) => void]> = [
    ['a flush of the view', () => void flushActiveEdits()],
    ['Alt+Enter on a link', (row) => fireEvent.keyDown(row, { key: 'Enter', altKey: true })],
  ];
  it.each(giveBack)('is once in the note when %s could not save it', async (_name, go) => {
    const text = 'kup żur [[Architektura Tauri]]';
    const app = await startApp();
    await openPage();
    const before = await texts(app);
    const row = openRow();
    typeInto(row, 'kup');
    await goHome();
    await comeBack();
    typeInto(row, text);
    app.failing.set('editor.command', 1);
    await act(async () => go(row));
    await settle();
    const again = document.querySelector<HTMLTextAreaElement>(
      '[data-testid="outliner-append-input"]',
    )!;
    expect(again).toHaveValue(text);
    expect(await texts(app)).toEqual([...before, 'kup']);
    fireEvent.blur(again);
    await settle();
    expect(await texts(app)).toEqual([...before, text]);
  });

  it('leaves its block in the list when it is closed before the save fails', async () => {
    const app = await startApp();
    await openPage();
    const before = await texts(app);
    let row = openRow();
    typeInto(row, TYPED);
    await goHome();
    await comeBack();
    typeInto(row, `${TYPED} i źdźbło`);
    app.failing.set('editor.command', 1);
    act(() => {
      void flushActiveEdits();
    });
    fireEvent.blur(row);
    await settle();
    expect(listed()).toEqual([expect.stringContaining(TYPED)]);
    // What did not get into it is handed over, and is not in the next row.
    expect(state().toasts).toEqual([
      expect.objectContaining({ message: expect.stringContaining(`${TYPED} i źdźbło`) as string }),
    ]);
    row = openRow();
    expect(row).toHaveValue('');
    typeInto(row, 'Następny');
    fireEvent.blur(row);
    await settle();
    expect(await texts(app)).toEqual([...before, TYPED, 'Następny']);
  });

  it('is moved in one command, which one undo takes back', async () => {
    const app = await startApp();
    await openPage();
    const before = await texts(app);
    const row = openRow();
    typeInto(row, TYPED);
    await goHome();
    await comeBack();
    typeInto(row, `${TYPED} i źdźbło`);
    fireEvent.keyDown(row, { key: 'Tab' });
    fireEvent.blur(row);
    await settle();
    expect(app.commands().map((command) => command.type)).toEqual(['appendBlock', 'appendBlock']);
    expect(await texts(app)).toEqual([...before, `${TYPED} i źdźbło`]);
    await act(() => state().runEditorCommand(PAGE, { type: 'undo' }));
    expect(await texts(app)).toEqual([...before, TYPED]);
  });

  it.each([
    ['refused', 'before'],
    ['cut off', 'after'],
  ])('is in the note when the save that moves it is %s', async (_name, when) => {
    const app = await startApp();
    await openPage();
    const before = await texts(app);
    const row = openRow();
    typeInto(row, TYPED);
    await goHome();
    await comeBack();
    fireEvent.keyDown(row, { key: 'Tab' });
    // The next Home moves it. The first command it sends is the last one for now.
    const { call } = app.base;
    const pass = call.bind(app.base) as (method: string, params: unknown) => Promise<unknown>;
    let sent = 0;
    app.base.call = (async (method: string, params: unknown) => {
      if (method !== 'editor.command') return pass(method, params);
      sent += 1;
      if (when === 'before' || sent > 1) throw new Error('dysk pełny');
      return pass(method, params);
    }) as typeof app.base.call;
    await goHome();
    expect(sent).toBeGreaterThan(0);
    app.base.call = call;
    await comeBack();
    expect(await texts(app)).toEqual([...before, TYPED]);
    expectOpen(row, TYPED);
    // Moved back and left: once in the note, where it was.
    fireEvent.keyDown(row, { key: 'Tab', shiftKey: true });
    fireEvent.blur(row);
    await settle();
    const { blocks } = await app.onDisk();
    expect(blocks.map((b) => b.text)).toEqual([...before, TYPED]);
    expect(blocks.at(-1)!.indent).toBe(0);
    expect(state().toasts).toEqual([]);
  });

  describe('gives way to what is pasted into it', () => {
    const LIST = '- żółw\n- gęś';
    const pasteList = (row: HTMLTextAreaElement) => {
      const clipboardData = {
        getData: (type: string) => (type === 'text/plain' ? LIST : ''),
        types: ['text/plain'],
        files: [],
        items: [],
      };
      act(() => void fireEvent.paste(row, { clipboardData }));
      return settle();
    };

    it.each([
      ['on the page', 'appendBlock'],
      ['below the block shown alone', 'insertBlockAfter'],
    ])('in one command %s, which one undo takes back', async (where, type) => {
      const app = await startApp();
      await openPage();
      if (where !== 'on the page') fireEvent.click(screen.getByTestId(`block-handle-${BLOCK}`));
      const row = openRow();
      typeInto(row, TYPED);
      await goHome();
      const saved = (await app.onDisk()).blocks;
      const at = saved.findIndex((b) => b.text === TYPED);
      await comeBack();
      typeInto(row, `${TYPED}:`);
      await pasteList(row);
      expect(app.commands()).toHaveLength(2);
      expect(app.commands()[1]).toMatchObject({
        type,
        text: `${TYPED}:`,
        paste: { markdown: LIST },
        insteadOf: { blockId: saved[at]!.id, reads: TYPED },
      });
      const now = saved.map((b) => b.text);
      now.splice(at, 1, `${TYPED}:żółw`, 'gęś');
      expect(await texts(app)).toEqual(now);
      await act(() => state().runEditorCommand(PAGE, { type: 'undo' }));
      expect(await texts(app)).toEqual(saved.map((b) => b.text));
    });

    it('before its save is answered', async () => {
      const app = await startApp();
      await openPage();
      const before = await texts(app);
      const row = openRow();
      typeInto(row, TYPED);
      const answer = holdAnswer(app);
      await goHome();
      await comeBack();
      await pasteList(row);
      await answer();
      expect(await texts(app)).toEqual([...before, `${TYPED}żółw`, 'gęś']);
      expect(state().toasts).toEqual([]);
    });

    it.each([
      ['refused', 0],
      ['cut off after its first command', 1],
    ])('and stays in the note when the paste is %s', async (_name, carriedOut) => {
      const app = await startApp();
      await openPage();
      const before = await texts(app);
      const row = openRow();
      typeInto(row, TYPED);
      await goHome();
      await comeBack();
      const { call } = app.base;
      const pass = call.bind(app.base) as (method: string, params: unknown) => Promise<unknown>;
      let sent = 0;
      app.base.call = (async (method: string, params: unknown) => {
        if (method === 'editor.command') {
          sent += 1;
          if (sent > carriedOut) throw new Error('dysk pełny');
        }
        return pass(method, params);
      }) as typeof app.base.call;
      await pasteList(row);
      app.base.call = call;
      if (carriedOut > 0) {
        expect(await texts(app)).toEqual([...before, `${TYPED}żółw`, 'gęś']);
        return;
      }
      expect(await texts(app)).toEqual([...before, TYPED]);
      // The row has both still, and stands for its block: left, it is in the note once.
      expect(row).toHaveValue(`${TYPED}${LIST}`);
      fireEvent.blur(row);
      await settle();
      expect(await texts(app)).toEqual([...before, `${TYPED}${LIST}`]);
    });
  });

  it('is one block below the block shown alone, moved right after it was saved', async () => {
    const app = await startApp();
    await openPage();
    const { blocks: before } = await app.onDisk();
    fireEvent.click(screen.getByTestId(`block-handle-${BLOCK}`));
    const row = openRow();
    typeInto(row, 'Pierwszy');
    fireEvent.keyDown(row, { key: 'Enter' });
    await settle();
    const at = before.findIndex((b) => b.id === BLOCK);
    const child = (await app.onDisk()).blocks[at + 1]!;
    typeInto(row, TYPED);
    holdLists(app);
    await goHome();
    fireEvent.keyDown(row, { key: 'Tab' });
    await goHome();
    fireEvent.keyDown(row, { key: 'Tab', shiftKey: true });
    fireEvent.blur(row);
    await settle();
    const expected = before.map((b) => [b.text, b.indent]);
    expected.splice(at + 1, 0, ['Pierwszy', child.indent], [TYPED, child.indent]);
    expect((await app.onDisk()).blocks.map((b) => [b.text, b.indent])).toEqual(expected);
    const place = { type: 'insertBlockAfter', afterBlockId: child.id };
    const insteadOf = { reads: TYPED };
    expect(app.commands().slice(1)).toMatchObject([
      { ...place, indent: child.indent },
      { ...place, indent: child.indent + 1, insteadOf },
      { ...place, indent: child.indent, insteadOf },
    ]);
    expect(state().toasts).toEqual([]);
  });

  it('is in the journal, with the composition in it untouched', async () => {
    const app = await startApp();
    const row = openRow(screen.getByTestId('journal-view'));
    act(() => row.focus());
    fireEvent.compositionStart(row);
    fireEvent.change(row, { target: { value: 'żó' } });
    const writes = watchWrites(row);
    await goHome();
    expect(app.commands()).toMatchObject([{ type: 'appendBlock', text: 'żó' }]);
    await comeBack();
    expect(writes()).toEqual([]);
    expectOpen(row, 'żó');
    fireEvent.change(row, { target: { value: 'żółć' } });
    fireEvent.compositionEnd(row, { data: 'żółć' });
    fireEvent.blur(row);
    await settle();
    expect(app.commands()[1]).toMatchObject({ type: 'updateBlock', text: 'żółć', baseText: 'żó' });
  });
});

describe('a field of the page left open with Home', () => {
  /** The page with `NOTE` in it and its properties open. */
  const start = async () => {
    const app = await startApp();
    await app.base.call('page.write', { pageId: PAGE, content: NOTE });
    // (The mock keeps a page's properties beside its text.)
    for (const [key, value, valueType] of [
      ['stan', 'otwarte', undefined],
      ['budżet', '12', 'number'],
    ] as const) {
      await app.base.call('page.setProperty', { pageId: PAGE, key, value, valueType });
    }
    await openPage();
    if (!screen.queryByTestId('page-properties')) {
      fireEvent.click(screen.getByTestId('page-properties-toggle'));
    }
    app.calls.length = 0;
    return app;
  };
  const property = async (app: Awaited<ReturnType<typeof startApp>>, key: string) =>
    (await app.onDisk()).properties.find((prop) => prop.key === key)?.value;
  const openValue = (key: string) => {
    fireEvent.click(screen.getByTestId(`typed-prop-input-${key}`));
    return screen.getByTestId<HTMLInputElement>(`typed-prop-input-${key}`);
  };

  it('writes a property once, and goes on from it', async () => {
    const app = await start();
    const input = openValue('stan');
    typeInto(input, 'w trakcie — żółty', 2);
    await goHome();
    expect(await property(app, 'stan')).toBe('w trakcie — żółty');
    await comeBack();
    await goHome();
    expectOpen(input, 'w trakcie — żółty', 2);
    expect(app.sent('page.setProperty')).toHaveLength(1);
    await comeBack();
    typeInto(input, 'w trakcie — żółty i mały');
    fireEvent.blur(input);
    await settle();
    expect(app.sent('page.setProperty')[1]).toMatchObject({
      value: 'w trakcie — żółty i mały',
      baseValue: 'w trakcie — żółty',
    });
    expect(state().toasts).toEqual([]);
  });

  it('writes the name of a property, whose row stays', async () => {
    const app = await start();
    fireEvent.doubleClick(screen.getByTestId('typed-prop-key-stan'));
    const input = screen.getByLabelText<HTMLInputElement>('Rename stan');
    typeInto(input, 'postęp', 3);
    await goHome();
    expect(await property(app, 'postęp')).toBe('otwarte');
    expect(await property(app, 'stan')).toBeUndefined();
    expectOpen(input, 'postęp', 3);
    await comeBack();
    typeInto(input, 'postęp prac');
    fireEvent.blur(input);
    await settle();
    const keys = (await app.onDisk()).properties.map((prop) => prop.key);
    expect(keys.filter((key) => /^(stan|postęp)/.test(key))).toEqual(['postęp prac']);
    expect(state().toasts).toEqual([]);
  });

  const fields: Array<[string, () => Field, () => Promise<string[]>]> = [
    [
      'a property',
      () => openValue('stan'),
      async () => (await state().client!.call('page.read', { pageId: PAGE })).properties.map((p) => p.value),
    ],
    [
      'the name of a property',
      () => {
        fireEvent.doubleClick(screen.getByTestId('typed-prop-key-stan'));
        return screen.getByLabelText('Rename stan');
      },
      async () => (await state().client!.call('page.read', { pageId: PAGE })).properties.map((p) => p.key),
    ],
    [
      'the title',
      () => screen.getByLabelText('Page title'),
      async () => [(await state().client!.call('page.read', { pageId: PAGE })).title],
    ],
  ];
  it.each(fields)(
    '%s is saved by the next Home also while the lists beside the note wait for their answers',
    async (_name, open, inNote) => {
      const app = await start();
      const input = open();
      typeInto(input, 'żółw');
      holdLists(app);
      await goHome();
      expect(await inNote()).toContain('żółw');
      await comeBack();
      typeInto(input, 'żółw i źdźbło');
      await goHome();
      expect(await inNote()).toContain('żółw i źdźbło');
      expect(await inNote()).not.toContain('żółw');
      expectOpen(input, 'żółw i źdźbło');
      expect(state().toasts).toEqual([]);
    },
  );

  it('keeps a text whose first half is a date a text', async () => {
    const app = await start();
    // (The shell reads a date in a text as one, and refuses "… rano" as a date.)
    const call = app.base.call.bind(app.base);
    app.base.call = (async (method: RpcMethodName, params: { value?: string }) => {
      const answer = await call(method, params as never);
      if (method !== 'page.setProperty' && method !== 'page.read') return answer;
      const { properties } = answer as { properties: Array<{ value: string }> };
      const typed = properties.map((prop) =>
        /^\d{4}-\d\d-\d\d$/.test(prop.value) ? { ...prop, valueType: 'date' } : prop,
      );
      return { ...(answer as object), properties: typed };
    }) as typeof app.base.call;
    const input = openValue('stan');
    typeInto(input, '2026-12-25');
    await goHome();
    await comeBack();
    expect(state().activePage?.properties.find((prop) => prop.key === 'stan')).toMatchObject({
      value: '2026-12-25',
      valueType: 'date',
    });
    expect(input.type).toBe('text');
    expectOpen(input, '2026-12-25');
    typeInto(input, '2026-12-25 późnym wieczorem');
    fireEvent.blur(input);
    await settle();
    expect(app.sent('page.setProperty')[1]).toEqual({
      pageId: PAGE,
      key: 'stan',
      value: '2026-12-25 późnym wieczorem',
      valueType: 'text',
      baseValue: '2026-12-25',
    });
    expect(state().toasts).toEqual([]);
  });

  it('writes YAML once, and keeps it as it was typed', async () => {
    const app = await start();
    fireEvent.click(screen.getByTestId('properties-view-tab-frontmatter'));
    const editor = screen.getByTestId<HTMLTextAreaElement>('properties-frontmatter-editor');
    const yaml = 'stan: źdźbło\nbudżet: 13\n';
    typeInto(editor, yaml, 8);
    await goHome();
    expect((await app.onDisk()).content).toContain('---\nstan: źdźbło\nbudżet: 13\n---\n');
    await comeBack();
    await goHome();
    expectOpen(editor, yaml, 8);
    fireEvent.click(screen.getByTestId('properties-view-tab-properties'));
    await settle();
    expect(app.sent('page.write')).toHaveLength(1);
  });

  it('keeps an unfinished YAML in the editor, and the note as it is', async () => {
    const app = await start();
    fireEvent.click(screen.getByTestId('properties-view-tab-frontmatter'));
    const editor = screen.getByTestId<HTMLTextAreaElement>('properties-frontmatter-editor');
    typeInto(editor, 'stan: otwarte\nbudż');
    await goHome();
    await comeBack();
    expectOpen(editor, 'stan: otwarte\nbudż');
    expect((await app.onDisk()).content).toBe(NOTE);
    expect(state().toasts).toEqual([]);
    typeInto(editor, 'stan: otwarte\nbudżet: 14');
    await goHome();
    expect((await app.onDisk()).content).toContain('budżet: 14\n---\n');
  });

  it('renames the page to a half-typed title, once, and goes on from the new name', async () => {
    const app = await start();
    const title = screen.getByLabelText<HTMLInputElement>('Page title');
    // The shell names a page's file after its title, and the page's id is that file.
    const call = app.base.call.bind(app.base);
    let named = { id: PAGE, title: '' };
    app.base.call = (async (method: RpcMethodName, params: { pageId?: string }) => {
      const asked = params.pageId === named.id ? { ...params, pageId: PAGE } : params;
      if (method === 'page.rename') {
        if (params.pageId !== named.id) {
          throw Object.assign(new Error('Page not found'), { code: 'not_found' });
        }
        const { title: to } = params as { title: string };
        named = { id: `Notatki/${to}.md`, title: to };
      }
      const answer = await call(method, asked as never);
      return method === 'page.rename' || (method === 'page.read' && asked !== params)
        ? { ...(answer as object), ...named }
        : answer;
    }) as typeof app.base.call;

    // (Between two words: the name has no space at its end, the field does.)
    typeInto(title, 'Żół ', 1);
    await goHome();
    expect(app.sent('page.rename')).toEqual([{ pageId: PAGE, title: 'Żół' }]);
    expect(state().activePageId).toBe('Notatki/Żół.md');
    expectOpen(title, 'Żół ', 1);
    await comeBack();
    await goHome();
    await comeBack();
    typeInto(title, 'Żółw');
    fireEvent.blur(title);
    await settle();
    expect(app.sent('page.rename').slice(1)).toEqual([{ pageId: 'Notatki/Żół.md', title: 'Żółw' }]);
    expect(state().toasts).toEqual([]);
    expect(title).toHaveValue('Żółw');
  });

  it('leaves the page its name while its title is emptied', async () => {
    const app = await start();
    const title = screen.getByLabelText<HTMLInputElement>('Page title');
    typeInto(title, '');
    await goHome();
    expectOpen(title, '');
    expect(app.sent('page.rename')).toEqual([]);
  });
});

/** A field on its own, with what the Android app has beside it. */
function renderBesideBridge(ui: ReactElement) {
  useAppStore.setState({ platform: 'android' });
  const both = (shown: ReactElement) => (
    <>
      <AndroidPlatformBridge />
      {shown}
    </>
  );
  const { rerender, unmount } = render(both(ui));
  return { show: (shown: ReactElement) => rerender(both(shown)), unmount };
}

describe('a property left open with Home', () => {
  const rowOf = (onSave: () => Promise<void>, valueType: string) => (value: string) => (
    <TypedPropertyRow
      pageId="Żółw.md"
      property={{ key: 'pole', value, valueType }}
      onSave={onSave}
      onDelete={vi.fn()}
    />
  );
  const openValue = () => {
    fireEvent.click(screen.getByTestId('typed-prop-input-pole'));
    return screen.getByTestId<HTMLInputElement>('typed-prop-input-pole');
  };

  it('keeps a number that is not one yet, unsaved and without a word', async () => {
    const onSave = vi.fn().mockResolvedValue(undefined);
    renderBesideBridge(rowOf(onSave, 'number')('12'));
    const input = openValue();
    typeInto(input, '12a');
    await goHome();
    expectOpen(input, '12a');
    expect(onSave).not.toHaveBeenCalled();
    expect(state().toasts).toEqual([]);
  });

  it.each([
    ['number', '1.50', '1.5', '1.505'],
    ['text', 'W toku ', 'W toku', 'W toku — żółty'],
  ])('is typed on when the note writes it another way (%s)', async (type, text, inNote, more) => {
    const onSave = vi.fn().mockResolvedValue(undefined);
    const row = rowOf(onSave, type);
    const { show } = renderBesideBridge(row('12'));
    const input = openValue();
    typeInto(input, text);
    await goHome();
    show(row(inNote));
    await goHome();
    expectOpen(input, text);
    expect(onSave).toHaveBeenCalledTimes(1);
    typeInto(input, more);
    fireEvent.blur(input);
    await settle();
    expect(onSave.mock.calls[1]).toEqual(['pole', more, type, inNote]);
  });

  it('takes the field of its type once it is left', async () => {
    const onSave = vi.fn().mockResolvedValue(undefined);
    const { show } = renderBesideBridge(rowOf(onSave, 'text')('otwarte'));
    const input = openValue();
    typeInto(input, '2026-12-25');
    await goHome();
    show(rowOf(onSave, 'date')('2026-12-25'));
    await comeBack();
    expectOpen(input, '2026-12-25');
    fireEvent.blur(input);
    await settle();
    expect(onSave).toHaveBeenCalledTimes(1);
    expect(screen.getByTestId('typed-prop-row-pole')).toHaveAttribute('data-type', 'date');
  });

  it.each([
    ['Home', () => setVisible(false)],
    ['a blur', () => fireEvent.blur(document.activeElement!)],
  ])('has its value as it was after names with a type of their own, by %s', async (_name, go) => {
    const onRenameKey = vi.fn().mockResolvedValue(undefined);
    const row = (key: string, value: string, valueType: string) => (
      <TypedPropertyRow
        pageId="Żółw.md"
        property={{ key, value, valueType }}
        onSave={vi.fn()}
        onRenameKey={onRenameKey}
        onDelete={vi.fn()}
      />
    );
    const { show } = renderBesideBridge(row('adres', 'Kraków, Rynek  5', 'text'));
    fireEvent.doubleClick(screen.getByTestId('typed-prop-key-adres'));
    const input = document.activeElement as HTMLInputElement;
    typeInto(input, 'alias');
    await goHome();
    // (The note has made a list of names of it.)
    show(row('alias', 'Kraków, Rynek 5', 'aliases'));
    await comeBack();
    // (One the note has already is refused, and changes nothing.)
    onRenameKey.mockRejectedValueOnce(Object.assign(new Error('zajęta'), { code: 'exists' }));
    typeInto(input, 'tagi');
    await goHome();
    await comeBack();
    expect(onRenameKey.mock.calls.splice(1)).toHaveLength(1);
    typeInto(input, 'tags');
    await goHome();
    show(row('tags', 'Kraków, Rynek-5', 'tags'));
    await comeBack();
    expectOpen(input, 'tags');
    typeInto(input, 'tags i ulica');
    act(() => void go());
    await settle();
    expect(onRenameKey.mock.calls).toEqual([
      ['adres', 'alias', 'Kraków, Rynek  5', 'text', 'Kraków, Rynek  5'],
      ['alias', 'tags', 'Kraków, Rynek  5', 'text', 'Kraków, Rynek 5'],
      ['tags', 'tags i ulica', 'Kraków, Rynek  5', 'text', 'Kraków, Rynek-5'],
    ]);
  });

  it('takes a value another program wrote meanwhile to its next name', async () => {
    const onRenameKey = vi.fn().mockResolvedValue(undefined);
    const row = (key: string, value: string, valueType: string) => (
      <TypedPropertyRow
        pageId="Żółw.md"
        property={{ key, value, valueType }}
        onSave={vi.fn()}
        onRenameKey={onRenameKey}
        onDelete={vi.fn()}
      />
    );
    const { show } = renderBesideBridge(row('adres', 'Kraków, Rynek 5', 'text'));
    fireEvent.doubleClick(screen.getByTestId('typed-prop-key-adres'));
    const input = document.activeElement as HTMLInputElement;
    typeInto(input, 'alias');
    await goHome();
    show(row('alias', 'Kraków, Rynek 5', 'aliases'));
    show(row('alias', 'Łódź, Piotrkowska 1', 'aliases'));
    await comeBack();
    typeInto(input, 'alias ulicy');
    fireEvent.blur(input);
    await settle();
    expect(onRenameKey.mock.calls[1]).toEqual([
      'alias',
      'alias ulicy',
      'Łódź, Piotrkowska 1',
      'aliases',
      'Łódź, Piotrkowska 1',
    ]);
  });

  it('is written once when it is left before the answer, and again when that one failed', async () => {
    for (const fails of [false, true]) {
      const onSave = vi.fn().mockImplementation(async () => {
        await new Promise((resolve) => setTimeout(resolve, 2));
        if (fails) throw new Error('dysk pełny');
      });
      renderBesideBridge(rowOf(onSave, 'text')('otwarte'));
      const input = openValue();
      typeInto(input, 'źdźbło');
      act(() => {
        setVisible(false);
        fireEvent.blur(input);
      });
      await settle();
      expect(onSave).toHaveBeenCalledTimes(fails ? 2 : 1);
      expect(state().toasts).toHaveLength(fails ? 1 : 0);
      cleanup();
    }
  });
});

describe('a table cell left open with Home', () => {
  const HEAD = ['Rzecz', 'Ile'];
  const tableOf = (cell: string): RichTableBlock => ({
    index: 0,
    startLine: 0,
    headers: HEAD,
    alignments: ['left', 'left'],
    rows: [[cell, '12']],
    evaluatedCells: [[cell, '12'].map((value) => ({ value, isFormula: false }))],
    hasFormulas: false,
  });
  const start = () => {
    const mutateTable = vi.fn().mockResolvedValue({});
    useAppStore.setState({ mutateTable });
    const ui = (cell: string) => <InteractiveTableBlock table={tableOf(cell)} pageId="Żółw.md" />;
    const { show } = renderBesideBridge(ui('Kawa'));
    fireEvent.click(screen.getByTestId('itable-cell-0-0'));
    return {
      input: screen.getByTestId<HTMLInputElement>('itable-cell-input'),
      show: (cell: string) => show(ui(cell)),
      mutateTable,
      written: () => mutateTable.mock.calls.map(([, , op]) => op as TableOp),
    };
  };

  it('is written once, and typed on', async () => {
    const { input, show, written } = start();
    typeInto(input, 'Żywa kawa ', 4);
    await goHome();
    expect(written()).toEqual([
      {
        type: 'setCell',
        row: 0,
        col: 0,
        value: 'Żywa kawa ',
        base: { headers: HEAD, rows: [['Kawa', '12']] },
      },
    ]);
    // A cell has no spaces around it in the note.
    show('Żywa kawa');
    await comeBack();
    await goHome();
    expectOpen(input, 'Żywa kawa ', 4);
    expect(written()).toHaveLength(1);
    await comeBack();
    typeInto(input, 'Żywa kawa i mleko');
    fireEvent.blur(input);
    await settle();
    expect(written()[1]).toMatchObject({
      value: 'Żywa kawa i mleko',
      base: { headers: HEAD, rows: [['Żywa kawa', '12']] },
    });
    expect(written()).toHaveLength(2);
  });

  it.each(['filtered', 'sorted'])('stays in its place in a %s table until it is left', async (by) => {
    const mutateTable = vi.fn().mockResolvedValue({});
    useAppStore.setState({ mutateTable });
    const ui = (things: string[]) => (
      <InteractiveTableBlock
        table={{
          ...tableOf(''),
          rows: things.map((thing) => [thing, '1']),
          evaluatedCells: things.map((thing) => [
            { value: thing, isFormula: false },
            { value: '1', isFormula: false },
          ]),
        }}
        pageId="Żółw.md"
      />
    );
    const shown = () =>
      Array.from(document.querySelectorAll('tbody [data-testid^="itable-cell-"]'))
        .map((cell) => /^itable-cell-(\d+)-0$/.exec(cell.getAttribute('data-testid')!)?.[1])
        .filter(Boolean);
    const { show } = renderBesideBridge(ui(['Kawa', 'Herbata', 'Kakao']));
    fireEvent.click(screen.getByTestId('itable-col-menu-0'));
    if (by === 'sorted') fireEvent.click(await screen.findByTestId('itable-sort-asc'));
    else {
      const filter = await screen.findByTestId('itable-filter-input');
      fireEvent.change(filter, { target: { value: 'ka' } });
    }
    const before = shown();
    fireEvent.click(screen.getByTestId('itable-cell-0-0'));
    const input = screen.getByTestId<HTMLInputElement>('itable-cell-input');
    typeInto(input, 'Ananas', 2);
    await goHome();
    show(ui(['Ananas', 'Herbata', 'Kakao']));
    await comeBack();
    expectOpen(input, 'Ananas', 2);
    typeInto(input, 'Ananas — suszony');
    fireEvent.blur(input);
    await settle();
    expect(mutateTable.mock.calls.map(([, , op]) => op as TableOp)).toMatchObject([
      { row: 0, col: 0, value: 'Ananas' },
      { row: 0, col: 0, value: 'Ananas — suszony' },
    ]);
    show(ui(['Ananas — suszony', 'Herbata', 'Kakao']));
    expect(shown()).not.toEqual(before);
  });

  it('is a draft again when it could not be written', async () => {
    const { input, mutateTable, written } = start();
    mutateTable.mockRejectedValueOnce(new Error('dysk pełny'));
    typeInto(input, 'Żywa kawa', 4);
    await goHome();
    expectOpen(input, 'Żywa kawa', 4);
    fireEvent.blur(input);
    await settle();
    expect(written()).toHaveLength(2);
    expect(written()[1]).toEqual(written()[0]);
  });
});

describe('a field typed on before Home has its answer', () => {
  /** A value as the shell keeps it, which refuses a text made from another one; the test answers. */
  const heldNote = () => {
    const answers: Array<(err?: Error) => void> = [];
    const note = { value: 'Kawa', sent: [] as string[], answer };
    const write = (text: string, base: string | undefined) => {
      note.sent.push(text);
      return new Promise<void>((resolve, reject) => {
        answers.push((err) => {
          if (err) reject(err);
          else if (base !== note.value) reject(new RpcCallError('changed meanwhile', 'conflict'));
          else {
            note.value = text;
            resolve();
          }
        });
      });
    };
    async function answer(err?: Error) {
      act(() => answers.shift()!(err));
      await settle();
    }
    return { note, write };
  };
  const fields: Array<[string, () => ReturnType<typeof openProperty>]> = [
    ['a property', () => openProperty()],
    ['a table cell', () => openCell()],
  ];
  const openProperty = () => {
    const { note, write } = heldNote();
    const { unmount } = renderBesideBridge(
      <TypedPropertyRow
        pageId="Żółw.md"
        property={{ key: 'pole', value: 'Kawa', valueType: 'text' }}
        onSave={(_key, value, _type, base) => write(value, base)}
        onDelete={vi.fn()}
      />,
    );
    fireEvent.click(screen.getByTestId('typed-prop-input-pole'));
    return { note, unmount, input: screen.getByTestId<HTMLInputElement>('typed-prop-input-pole') };
  };
  const openCell = () => {
    const { note, write } = heldNote();
    const mutateTable = vi.fn(async (_page: string, _index: number, op: TableOp) => {
      if (op.type === 'setCell') await write(op.value, op.base?.rows[0]![0]);
      return {};
    });
    useAppStore.setState({ mutateTable: mutateTable as never });
    const table: RichTableBlock = {
      index: 0,
      startLine: 0,
      headers: ['Rzecz'],
      alignments: ['left'],
      rows: [['Kawa']],
      evaluatedCells: [[{ value: 'Kawa', isFormula: false }]],
      hasFormulas: false,
    };
    const { unmount } = renderBesideBridge(
      <InteractiveTableBlock table={table} pageId="Żółw.md" />,
    );
    fireEvent.click(screen.getByTestId('itable-cell-0-0'));
    return { note, unmount, input: screen.getByTestId<HTMLInputElement>('itable-cell-input') };
  };

  const TYPED = 'Żywa kawa';
  const MORE = 'Żywa kawa i źdźbło';
  const FULL = new Error('dysk pełny');
  const ways: Array<[string, (app: ReturnType<typeof openProperty>) => unknown]> = [
    ['a blur', ({ input }) => fireEvent.blur(input)],
    [
      'Enter',
      ({ input }) =>
        input.form ? fireEvent.submit(input.form) : fireEvent.keyDown(input, { key: 'Enter' }),
    ],
    ['Home', () => setVisible(false)],
    ['a lock', () => flushActiveEdits()],
    ['the end of its view', ({ unmount }) => unmount()],
  ];
  const cases = fields.flatMap(([field, open]) =>
    ways.flatMap(([way, go]) =>
      [undefined, FULL].map((err) => ({ field, open, way, go, err, first: err ? 'fails' : 'lands' })),
    ),
  );
  it.each(cases)('$field is saved by $way when the first save $first', async ({ open, go, err }) => {
    const app = open();
    typeInto(app.input, TYPED);
    await goHome();
    await comeBack();
    typeInto(app.input, MORE);
    act(() => void go(app));
    await app.note.answer(err);
    await app.note.answer();
    expect(app.note.value).toBe(MORE);
    expect(app.note.sent).toEqual([TYPED, MORE]);
    expect(state().toasts).toEqual([]);
  });

  it.each(cases.filter(({ way }) => way === 'a blur' || way === 'Home'))(
    '$field left by $way stays out of a value changed meanwhile, when the first save $first',
    async ({ open, go, err }) => {
      const app = open();
      typeInto(app.input, TYPED);
      await goHome();
      await comeBack();
      typeInto(app.input, MORE);
      act(() => void go(app));
      await app.note.answer(err);
      app.note.value = 'Cudze';
      await app.note.answer();
      expect(app.note.value).toBe('Cudze');
      if (app.input.isConnected && app.input.value === MORE) {
        // (After Home it is a draft again: whoever leaves it is told.)
        await comeBack();
        fireEvent.blur(app.input);
        await settle();
        await app.note.answer();
      }
      expect(app.note.value).toBe('Cudze');
      expect(state().toasts).toEqual([
        expect.objectContaining({ message: expect.stringContaining(MORE) as string }),
      ]);
    },
  );

  it.each(fields)('%s given up with Escape is not written after all when the save fails', async (_name, open) => {
    const { input, note } = open();
    typeInto(input, TYPED);
    await goHome();
    await comeBack();
    fireEvent.keyDown(input, { key: 'Escape' });
    await note.answer(FULL);
    expect(note.sent).toEqual([TYPED]);
    expect(note.value).toBe('Kawa');
    expect(state().toasts).toEqual([]);
  });

  it.each([
    ['lands', undefined],
    ['fails', FULL],
  ])('front matter is applied once, made from what the note has after the first save %s', async (_name, err) => {
    const { note, write } = heldNote();
    const noteOf = (yaml: string) => `---\n${yaml}\n---\nTreść\n`;
    note.value = noteOf('autor: Jan');
    renderBesideBridge(
      <FrontmatterEditor pageId="Żółw.md" content={note.value} onApplyContent={write} />,
    );
    const editor = screen.getByTestId<HTMLTextAreaElement>('properties-frontmatter-editor');
    typeInto(editor, 'autor: Adam');
    await goHome();
    await comeBack();
    typeInto(editor, 'autor: Adam Żółw');
    fireEvent.click(screen.getByTestId('properties-frontmatter-apply'));
    expect(editor).toHaveValue('autor: Adam Żółw');
    await note.answer(err);
    await note.answer();
    expect(note.value).toBe(noteOf('autor: Adam Żółw'));
    expect(note.sent).toEqual([noteOf('autor: Adam'), noteOf('autor: Adam Żółw')]);
    expect(screen.getByTestId('properties-frontmatter-status').dataset.error).toBe('false');
    expect(state().toasts).toEqual([]);
  });

  it.each(fields)('%s typed back is what it was, whatever became of the save', async (_name, open) => {
    for (const err of [undefined, FULL]) {
      const { input, note } = open();
      typeInto(input, TYPED);
      await goHome();
      await comeBack();
      typeInto(input, 'Kawa');
      fireEvent.blur(input);
      await note.answer(err);
      if (!err) await note.answer();
      expect(note.value).toBe('Kawa');
      expect(note.sent).toEqual(err ? [TYPED] : [TYPED, 'Kawa']);
      expect(state().toasts).toEqual([]);
      cleanup();
    }
  });
});

describe('a cell of a base left open with Home', () => {
  const ROW = 'Projekty/Zażółć.md';
  const cellOf = (text: string) => ({ text, empty: text === '', markdown: text, error: false });
  const block: RichBaseBlock = {
    index: 0,
    startLine: 0,
    title: 'Projekty',
    kind: 'table',
    activeView: 0,
    views: [{ index: 0, name: 'Table', kind: 'table' }],
    columns: [
      { id: 'note.status', label: 'Status', property: 'status', typeName: 'text', editable: true },
      { id: 'note.opis', label: 'Opis', property: 'opis', typeName: 'text', editable: true },
    ],
    rows: [{ path: ROW, title: 'Zażółć', cells: [cellOf('Nowe'), cellOf('')] }],
    groups: [],
    total: 1,
    limited: false,
  };
  const withStatus = (status: string): RichBaseBlock => ({
    ...block,
    rows: [{ ...block.rows[0]!, cells: [cellOf(status), cellOf('')] }],
  });

  const start = (onCellsSave: (changes: Array<{ value: string }>) => Promise<boolean[]>) => {
    const ui = (shown: RichBaseBlock) => (
      <BaseBlockRenderer block={shown} onCellsSave={onCellsSave} />
    );
    const { show, unmount } = renderBesideBridge(ui(block));
    fireEvent.click(within(screen.getByTestId(`base-cell-${ROW}-note.status`)).getByRole('button'));
    const input = screen.getByTestId<HTMLInputElement>('base-cell-input');
    return { input, show: (shown: RichBaseBlock) => show(ui(shown)), unmount };
  };

  it('is written once, and typed on', async () => {
    const saves: string[] = [];
    const { input, show } = start(async ([change]) => {
      saves.push(change!.value);
      return [true];
    });
    typeInto(input, 'W toku — żółty', 3);
    await goHome();
    expect(saves).toEqual(['W toku — żółty']);
    show(withStatus('W toku — żółty'));
    await comeBack();
    await goHome();
    expectOpen(input, 'W toku — żółty', 3);
    expect(saves).toHaveLength(1);
    typeInto(input, 'W toku — żółty i mały');
    fireEvent.blur(input);
    await settle();
    expect(saves).toEqual(['W toku — żółty', 'W toku — żółty i mały']);
  });

  it('is a draft again when it was refused', async () => {
    const saves: string[] = [];
    const { input } = start(async ([change]) => {
      saves.push(change!.value);
      return [saves.length > 1];
    });
    typeInto(input, 'W toku', 3);
    await goHome();
    expectOpen(input, 'W toku', 3);
    // Not a word of it: it is a draft still, and whoever leaves it is told.
    expect(state().toasts).toEqual([]);
    fireEvent.blur(input);
    await settle();
    expect(saves).toEqual(['W toku', 'W toku']);
  });

  it('is typed on from the text a lock or a closing view asked for', async () => {
    for (const isRefused of [false, true]) {
      const saves: string[] = [];
      const { input, show } = start(async ([change]) => {
        saves.push(change!.value);
        return [!(isRefused && saves.length === 1)];
      });
      typeInto(input, 'W toku — żółty', 3);
      await act(async () => {
        await Promise.all(flushActiveEdits());
      });
      if (!isRefused) show(withStatus('W toku — żółty'));
      expectOpen(input, 'W toku — żółty', 3);
      typeInto(input, 'W toku — żółty i mały');
      fireEvent.blur(input);
      await settle();
      expect(saves).toEqual(['W toku — żółty', 'W toku — żółty i mały']);
      cleanup();
    }
  });

  it('is asked for again when it was refused while its cell stayed open', async () => {
    const saves: string[] = [];
    const { input } = start(async ([change]) => {
      saves.push(change!.value);
      return [saves.length > 1];
    });
    typeInto(input, 'W toku');
    await act(async () => {
      await Promise.all(flushActiveEdits());
    });
    expectOpen(input, 'W toku');
    fireEvent.blur(input);
    await settle();
    expect(saves).toEqual(['W toku', 'W toku']);
  });

  it('stays open in a base its new value takes it out of, or reads as another type', async () => {
    const saves: Array<{ value: string; valueType?: string }> = [];
    const { input, show } = start(async ([change]) => {
      const { value, valueType } = change as { value: string; valueType?: string };
      saves.push({ value, valueType });
      return [true];
    });
    typeInto(input, '2026-12-25', 4);
    await goHome();
    show({
      ...block,
      columns: [{ ...block.columns[0]!, typeName: 'date' }, block.columns[1]!],
      rows: [],
      total: 0,
    });
    await comeBack();
    expect(input.type).toBe('text');
    expectOpen(input, '2026-12-25', 4);
    typeInto(input, '2026-12-25 rano — źle');
    fireEvent.blur(input);
    await settle();
    expect(saves).toEqual([
      { value: '2026-12-25', valueType: 'text' },
      { value: '2026-12-25 rano — źle', valueType: 'text' },
    ]);
    // Left: the base is as it reads now.
    expect(screen.queryByTestId(`base-cell-${ROW}-note.status`)).toBeNull();
  });

  it('is saved, and its cell closed, when another base is shown', async () => {
    const saves: string[] = [];
    const { input, show } = start(async ([change]) => {
      saves.push(change!.value);
      return [true];
    });
    typeInto(input, 'W toku');
    await goHome();
    typeInto(input, 'W toku — żółw');
    show({ ...block, activeView: 1, rows: [], total: 0 });
    await settle();
    expect(saves).toEqual(['W toku', 'W toku — żółw']);
    expect(input.isConnected).toBe(false);
  });

  it('is written when its view is closed or its row goes', async () => {
    for (const close of ['view', 'row'] as const) {
      const saves: string[] = [];
      const app = start(async ([change]) => {
        saves.push(change!.value);
        return [true];
      });
      typeInto(app.input, 'Gotowe — źdźbło');
      if (close === 'view') app.unmount();
      else app.show({ ...block, rows: [], total: 0 });
      await settle();
      expect(saves).toEqual(['Gotowe — źdźbło']);
      cleanup();
    }
  });
});

describe('a Source editor left open with Home before its autosave', () => {
  it.each(['page', 'journal'] as const)('is in the note at once (%s)', async (place) => {
    const app = await startApp();
    await act(async () => {
      await state().updateSettings({ editorSourceMode: true });
    });
    let field: HTMLTextAreaElement;
    if (place === 'page') {
      await openPage();
      field = await screen.findByLabelText<HTMLTextAreaElement>('Page Markdown source');
    } else {
      field = await waitFor(() => {
        const day = document.querySelector<HTMLTextAreaElement>('.journal-day__source');
        expect(day).toBeEnabled();
        return day!;
      });
    }
    const pageId =
      place === 'page' ? PAGE : field.dataset.testid!.replace('journal-day-source-', '');
    const text = `${field.value.trimEnd()}\n- dopisane — żółć`;
    app.calls.length = 0;
    typeInto(field, text, 5);
    // (The autosave comes 450 ms after the last key.)
    await goHome();
    expect(app.sent('page.write')).toMatchObject([{ pageId, content: text }]);
    expect((await app.onDisk(pageId)).content.trimEnd()).toBe(text);
    expectOpen(field, text, 5);
    await comeBack();
    await goHome();
    fireEvent.blur(field);
    await settle();
    expect(app.sent('page.write')).toHaveLength(1);
  });
});

describe('Home with "lock in the background"', () => {
  const fields: Array<[string, RpcMethodName, () => Field]> = [
    ['a block', 'editor.command', () => openBlock(BLOCK)],
    ['the "add a block" row', 'editor.command', () => openRow()],
    ['the title', 'page.rename', () => screen.getByLabelText<HTMLInputElement>('Page title')],
    [
      'a property',
      'page.setProperty',
      () => {
        if (!screen.queryByTestId('page-properties')) {
          fireEvent.click(screen.getByTestId('page-properties-toggle'));
        }
        fireEvent.click(screen.getByTestId('typed-prop-input-obszar'));
        return screen.getByTestId<HTMLInputElement>('typed-prop-input-obszar');
      },
    ],
  ];
  it.each(fields)('saves %s before the lock, once', async (_name, method, open) => {
    const app = await startApp();
    await openPage();
    await act(async () => {
      await state().configureAppLock({ lockOnBackground: true });
    });
    expect(state().lockStatus).toMatchObject({ locked: false, lockOnBackground: true });
    typeInto(open(), 'Przed blokadą — żółw');
    app.calls.length = 0;
    await goHome();
    const order = app.calls.map((call) => call.method);
    expect(order).toContain('lock.activity');
    expect(order.indexOf(method)).toBeGreaterThanOrEqual(0);
    expect(order.indexOf(method)).toBeLessThan(order.indexOf('lock.activity'));
    await comeBack();
    expect(state().lockStatus.locked).toBe(true);
    expect(app.sent(method)).toHaveLength(1);
    expect(state().toasts).toEqual([]);
  });

  /** The app with the setting on, and what it told the shell of being left and opened again. */
  async function startLocking() {
    const app = await startApp();
    await act(async () => {
      await state().configureAppLock({ lockOnBackground: true });
    });
    const told = () => app.sent('lock.activity').map((params) => params.event);
    return { ...app, told };
  }

  it('locks at once on the return while an agent has not taken the message yet', async () => {
    const app = await startLocking();
    const call = app.base.call.bind(app.base);
    let answer = () => {};
    app.base.call = (async (method: RpcMethodName, params: never) => {
      if (method === 'agents.send') await new Promise<void>((resolve) => (answer = resolve));
      return call(method, params);
    }) as typeof call;
    await act(async () => {
      await state().navigate({ destination: 'agents' });
    });
    const field = await screen.findByTestId<HTMLTextAreaElement>('chat-composer-input');
    fireEvent.change(field, { target: { value: 'Zażółć gęślą jaźń' } });
    fireEvent.click(screen.getByTestId('chat-send'));
    app.calls.length = 0;
    await goHome();
    await comeBack();
    expect(app.told()).toEqual(['background', 'foreground']);
    expect(state().lockStatus.locked).toBe(true);
    await act(async () => answer());
  });

  it('locks also when the return comes before a slow save is answered', async () => {
    const app = await startLocking();
    let answer = () => {};
    draftSave(new Promise<void>((resolve) => (answer = resolve)));
    app.calls.length = 0;
    await goHome();
    await comeBack();
    await act(async () => answer());
    await settle();
    expect(app.told()).toEqual(['background', 'foreground']);
    expect(state().lockStatus.locked).toBe(true);
  });
});
