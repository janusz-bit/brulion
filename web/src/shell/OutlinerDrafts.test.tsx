import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type EditorCommand,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { flushActiveEdits } from './draftFlush';

// What is typed into a block is never dropped: not when the view is closed under it, not when
// the block changes or goes away while it is typed into.

const PAGE = 'page-nocny2';
const TYPED = 'p-n2-3';
const TYPED_TEXT =
  'Trzy głosy typografii: Literata do czytania, Inter do obsługi, JetBrains Mono do liczb i dat.';

function setDesktopViewport() {
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
  window.dispatchEvent(new Event('resize'));
}

/** The mock notebook, with the editor commands of every caller written down. */
async function openPage() {
  setDesktopViewport();
  const base = createMockTransport();
  const commands: EditorCommand[] = [];
  /** How many of the next commands fail before they reach the note. */
  const failing = { next: 0 };
  /** The note locks: what is sent now is saved, and answered without the text. */
  const locking = { now: false };
  const transport: RpcTransport = {
    kind: base.kind,
    call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      if (method === 'editor.command') {
        commands.push((params as RpcParams<'editor.command'>).command);
        if (failing.next > 0) {
          failing.next -= 1;
          return Promise.reject(new Error('dysk pełny'));
        }
        if (locking.now) {
          const answer = { pageId: PAGE, mode: 'outline', blocks: [], source: '', locked: true };
          return Promise.resolve(answer as unknown as RpcResult<M>);
        }
      }
      return base.call(method, params);
    },
    subscribe: (listener) => base.subscribe(listener),
  };
  const client = new BrulionClient(transport);
  render(<App client={client} />);
  await screen.findByTestId('journal-view');
  fireEvent.click(
    within(screen.getByTestId('tab-strip')).getByRole('button', { name: 'Nocny 2 — założenia' }),
  );
  const pageView = await screen.findByTestId('page-view');
  /** Another window, another program: a command the outliner on screen did not send. */
  const fromOutside = async (command: EditorCommand) => {
    await act(async () => {
      await base.call('editor.command', { pageId: PAGE, command });
    });
  };
  const texts = async () =>
    (await base.call('page.read', { pageId: PAGE })).blocks.map((block) => block.text);
  return { pageView, commands, failing, locking, fromOutside, texts };
}

function blockInput(container: HTMLElement, blockId: string) {
  return container.querySelector<HTMLTextAreaElement>(`textarea[data-block-input="${blockId}"]`);
}

/** Clicks into the block and types `text` over what it holds — without leaving it. */
function typeInto(container: HTMLElement, blockId: string, text: string): HTMLTextAreaElement {
  const row = container.querySelector<HTMLElement>(`[data-block-id="${blockId}"]`);
  if (!row) throw new Error(`no block ${blockId}`);
  fireEvent.click(row.querySelector<HTMLElement>('.block-content')!);
  const input = blockInput(container, blockId);
  if (!input) throw new Error(`block ${blockId} is not edited after a click`);
  fireEvent.change(input, { target: { value: text } });
  return input;
}

const toastTexts = () => useAppStore.getState().toasts.map((toast) => toast.message);

beforeEach(() => {
  window.localStorage.clear();
  useAppStore.getState().dispose();
});

afterEach(() => {
  vi.restoreAllMocks();
  useAppStore.getState().dispose();
});

describe('what is typed into the row that adds a block', () => {
  const typeRow = (text: string) => {
    fireEvent.click(screen.getByTestId('outliner-append-trigger'));
    fireEvent.change(row()!, { target: { value: text } });
  };
  const row = () => screen.queryByTestId<HTMLTextAreaElement>('outliner-append-input');
  const save = () => {
    let saves: Promise<unknown>[] = [];
    act(() => {
      saves = flushActiveEdits();
    });
    return saves;
  };

  it('is added once when the app saves it and the row is left after that', async () => {
    const { commands, texts } = await openPage();
    typeRow('Nowy wiersz — żółw');
    const saves = save();
    expect(saves).toHaveLength(1);
    await act(async () => void (await Promise.allSettled(saves)));
    fireEvent.blur(row()!);
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'tasks' });
    });
    expect(commands.filter((command) => command.type === 'appendBlock')).toHaveLength(1);
    expect((await texts()).filter((text) => text === 'Nowy wiersz — żółw')).toHaveLength(1);
  });

  it('is in the row again when it could not be added, and is not put over what came since', async () => {
    const { commands, failing } = await openPage();
    typeRow(' Nowy wiersz — żółw ');
    failing.next = 2;
    const refused = save();
    expect(row()).toHaveValue('');
    await act(async () => void (await Promise.allSettled(refused)));
    expect(row()).toHaveValue(' Nowy wiersz — żółw ');

    const again = save();
    fireEvent.change(row()!, { target: { value: 'Coś innego' } });
    await act(async () => void (await Promise.allSettled(again)));
    expect(row()).toHaveValue('Coś innego');
    expect(commands).toHaveLength(2);
  });
});

describe('what is typed into a block when its editor goes away without a blur', () => {
  it('is saved when the view is closed under it', async () => {
    const { pageView, commands, texts } = await openPage();
    typeInto(pageView, TYPED, `${TYPED_TEXT} — dopisane: żółw`);
    expect(commands).toEqual([]);

    // A shortcut to another view, a tray action, a link from outside: no blur comes first.
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'tasks' });
    });

    await waitFor(async () => expect(await texts()).toContain(`${TYPED_TEXT} — dopisane: żółw`));
    expect(commands).toEqual([
      {
        type: 'updateBlock',
        blockId: TYPED,
        text: `${TYPED_TEXT} — dopisane: żółw`,
        baseText: TYPED_TEXT,
      },
    ]);
    expect(toastTexts()).toEqual([]);
  });

  it('is saved once when the blur had already saved it', async () => {
    const { pageView, commands, texts } = await openPage();
    const input = typeInto(pageView, TYPED, `${TYPED_TEXT} — raz`);
    fireEvent.blur(input);
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'tasks' });
    });
    await waitFor(async () => expect(await texts()).toContain(`${TYPED_TEXT} — raz`));
    expect(commands.filter((command) => command.type === 'updateBlock')).toHaveLength(1);
  });

  it('is saved again when the view is closed after a save that failed', async () => {
    const { pageView, commands, failing, texts } = await openPage();
    typeInto(pageView, TYPED, `${TYPED_TEXT} — dopisane: żółw`);
    failing.next = 1;
    const saves = flushActiveEdits();
    expect(saves).toHaveLength(1);
    await act(async () => void (await Promise.allSettled(saves)));
    expect(await texts()).toContain(TYPED_TEXT);

    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'tasks' });
    });
    await waitFor(async () => expect(await texts()).toContain(`${TYPED_TEXT} — dopisane: żółw`));
    // The same save twice, the second one with the text that is still in the note as its base.
    const save = {
      type: 'updateBlock',
      blockId: TYPED,
      text: `${TYPED_TEXT} — dopisane: żółw`,
      baseText: TYPED_TEXT,
    };
    expect(commands).toEqual([save, save]);
    // The failure was told, the save after it was not.
    expect(toastTexts()).toEqual(['dysk pełny']);
  });

  it('is saved by the next key after a save that failed, and that key does its step', async () => {
    const { pageView, commands, failing, texts } = await openPage();
    const input = typeInto(pageView, 'p-n2-5', 'Pisane dalej: żółw');
    failing.next = 1;
    await act(async () => void (await Promise.allSettled(flushActiveEdits())));
    fireEvent.keyDown(input, { key: 'Tab' });
    await waitFor(async () => expect(await texts()).toContain('Pisane dalej: żółw'));
    await waitFor(() =>
      expect(commands.map(({ type }) => type)).toEqual([
        'updateBlock',
        'updateBlock',
        'indentBlock',
      ]),
    );
  });

  it('is saved again in a note that was locked and opened, as the text it was before', async () => {
    const { pageView, commands, locking } = await openPage();
    const input = typeInto(pageView, TYPED, 'Zapisane przy blokadzie: żółw');
    locking.now = true;
    fireEvent.keyDown(input, { key: 'Tab' });
    await waitFor(() => expect(commands).toHaveLength(1));
    // The lock takes the blocks away, the unlock brings them back: this one reads as before.
    const show = (blocks: (typeof open)['blocks']) =>
      act(async () => useAppStore.setState({ activePage: { ...open, blocks } }));
    const open = useAppStore.getState().activePage!;
    await show([]);
    locking.now = false;
    await show(open.blocks);
    expect(commands).toHaveLength(1);

    fireEvent.blur(typeInto(pageView, TYPED, 'Zapisane przy blokadzie: żółw'));
    await waitFor(() => expect(commands).toHaveLength(2));
    expect(commands[1]).toMatchObject({
      type: 'updateBlock',
      text: 'Zapisane przy blokadzie: żółw',
      baseText: TYPED_TEXT,
    });
  });

  it('is saved with the text of the note as its base after two saves at once that failed', async () => {
    const { pageView, commands, failing, texts } = await openPage();
    failing.next = 2;
    typeInto(pageView, TYPED, `${TYPED_TEXT} — żółw`);
    const first = flushActiveEdits();
    typeInto(pageView, TYPED, `${TYPED_TEXT} — żółw i jeż`);
    const second = flushActiveEdits();
    await act(async () => void (await Promise.allSettled([...first, ...second])));

    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'tasks' });
    });
    await waitFor(async () => expect(await texts()).toContain(`${TYPED_TEXT} — żółw i jeż`));
    expect(commands).toHaveLength(3);
    expect(commands.at(-1)).toMatchObject({ baseText: TYPED_TEXT });
    expect(toastTexts()).toEqual(['dysk pełny']);
  });

  it('is saved into its own page when the view shows another page', async () => {
    const { pageView, commands, texts } = await openPage();
    typeInto(pageView, TYPED, `${TYPED_TEXT} — przed inną stroną`);
    await act(async () => {
      await useAppStore.getState().openPage('page-tauri');
    });
    await waitFor(async () => expect(await texts()).toContain(`${TYPED_TEXT} — przed inną stroną`));
    expect(commands).toHaveLength(1);
    expect(useAppStore.getState().activePage?.id).toBe('page-tauri');
    // Nothing of it went into the page that is shown now.
    expect(useAppStore.getState().activePage?.blocks.some((b) => b.text.includes('inną stroną'))).toBe(
      false,
    );
  });

  it('saves the "add a block" row too', async () => {
    const { pageView, commands, texts } = await openPage();
    fireEvent.click(within(pageView).getByTestId('outliner-append-trigger'));
    const draft = await within(pageView).findByTestId('outliner-append-input');
    fireEvent.change(draft, { target: { value: 'Wiersz dodawania: gęś' } });
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'tasks' });
    });
    await waitFor(async () => expect((await texts()).at(-1)).toBe('Wiersz dodawania: gęś'));
    expect(commands).toEqual([
      { type: 'appendBlock', text: 'Wiersz dodawania: gęś', indent: 0, isTask: false },
    ]);
  });
});

describe('a block that changes while it is typed into', () => {
  it('keeps what is typed, and saves both when the block changed under it', async () => {
    const { pageView, commands, fromOutside, texts } = await openPage();
    const input = typeInto(pageView, TYPED, `${TYPED_TEXT} — moje`);

    await fromOutside({ type: 'updateBlock', blockId: TYPED, text: 'Zmienione gdzie indziej: żółw' });
    // The block took the change, the editor did not throw the typing away for it.
    await waitFor(() =>
      expect(
        useAppStore.getState().activePage?.blocks.find((b) => b.id === TYPED)?.text,
      ).toBe('Zmienione gdzie indziej: żółw'),
    );
    expect(blockInput(pageView, TYPED)).toHaveValue(`${TYPED_TEXT} — moje`);

    commands.length = 0;
    fireEvent.blur(input);
    await waitFor(() => expect(commands).toHaveLength(1));
    expect(commands[0]).toEqual({
      type: 'updateBlock',
      blockId: TYPED,
      text: `${TYPED_TEXT} — moje`,
      baseText: TYPED_TEXT,
    });
    // Both are there, the typing right below the block as it was changed; and it is said.
    await waitFor(async () => {
      const all = await texts();
      const at = all.indexOf('Zmienione gdzie indziej: żółw');
      expect(at).toBeGreaterThanOrEqual(0);
      expect(all[at + 1]).toBe(`${TYPED_TEXT} — moje`);
    });
    expect(toastTexts()).toEqual([
      'Ten blok zmienił się w pliku, kiedy w nim pisano. To, co wpisano, jest w osobnym bloku pod nim.',
    ]);
  });

  it('does not take a step on the changed block: the typing is kept and edited on', async () => {
    const { pageView, commands, fromOutside, texts } = await openPage();
    typeInto(pageView, 'p-n2-5', 'Moje, pisane dalej');
    await fromOutside({ type: 'updateBlock', blockId: 'p-n2-5', text: 'Zmienione gdzie indziej' });
    await waitFor(() =>
      expect(
        useAppStore.getState().activePage?.blocks.find((b) => b.id === 'p-n2-5')?.text,
      ).toBe('Zmienione gdzie indziej'),
    );

    // Tab would indent the block: the save before it finds the block changed.
    commands.length = 0;
    fireEvent.keyDown(blockInput(pageView, 'p-n2-5')!, { key: 'Tab' });
    await waitFor(async () => expect(await texts()).toContain('Moje, pisane dalej'));
    // The other program's block was not indented for it, and the block that holds the typing is
    // the one edited now.
    expect(commands.map((command) => command.type)).toEqual(['updateBlock']);
    expect(pageView.querySelector('[data-block-id="p-n2-5"]')).toHaveAttribute('data-indent', '0');
    await waitFor(() => {
      const edited = pageView.querySelector<HTMLTextAreaElement>('textarea[data-block-input]');
      expect(edited).toHaveValue('Moje, pisane dalej');
      expect(edited?.dataset.blockInput).not.toBe('p-n2-5');
    });
    expect(toastTexts()).toHaveLength(1);
  });

  it('follows a change that comes while nothing was typed, and then types over that', async () => {
    const { pageView, commands, fromOutside, texts } = await openPage();
    const row = pageView.querySelector<HTMLElement>(`[data-block-id="${TYPED}"]`)!;
    fireEvent.click(row.querySelector<HTMLElement>('.block-content')!);
    await fromOutside({ type: 'updateBlock', blockId: TYPED, text: 'Zmienione gdzie indziej' });
    await waitFor(() => expect(blockInput(pageView, TYPED)).toHaveValue('Zmienione gdzie indziej'));

    commands.length = 0;
    const input = blockInput(pageView, TYPED)!;
    fireEvent.change(input, { target: { value: 'Zmienione gdzie indziej — i moje' } });
    fireEvent.blur(input);
    await waitFor(() => expect(commands).toHaveLength(1));
    expect(commands[0]).toMatchObject({ baseText: 'Zmienione gdzie indziej' });
    await waitFor(async () => expect(await texts()).toContain('Zmienione gdzie indziej — i moje'));
    expect(await texts()).not.toContain('Zmienione gdzie indziej');
    expect(toastTexts()).toEqual([]);
  });

  it('takes two saves in a row for what they are, not for a change from elsewhere', async () => {
    const { pageView, commands, texts } = await openPage();
    const before = (await texts()).length;
    const input = typeInto(pageView, 'p-n2-5', 'Pierwsza wersja');
    // Tab saves and indents; typed on and saved again before the first answer is back.
    fireEvent.keyDown(input, { key: 'Tab' });
    fireEvent.change(blockInput(pageView, 'p-n2-5')!, { target: { value: 'Pierwsza wersja i druga' } });
    fireEvent.keyDown(blockInput(pageView, 'p-n2-5')!, { key: 'Tab', shiftKey: true });

    await waitFor(async () => expect(await texts()).toContain('Pierwsza wersja i druga'));
    await waitFor(() =>
      expect(commands.filter((c) => c.type === 'updateBlock')).toEqual([
        expect.objectContaining({ text: 'Pierwsza wersja' }),
        expect.objectContaining({ text: 'Pierwsza wersja i druga', baseText: 'Pierwsza wersja' }),
      ]),
    );
    expect((await texts()).length).toBe(before);
    expect(toastTexts()).toEqual([]);
  });

  it('keeps the typing as a new block when another program took the block away', async () => {
    const { pageView, fromOutside, texts } = await openPage();
    typeInto(pageView, TYPED, `${TYPED_TEXT} — pisane, gdy blok znika`);

    await fromOutside({ type: 'deleteBlock', blockId: TYPED });

    await waitFor(async () => {
      const all = await texts();
      // Where the block was: right after the block before it.
      const parent = all.findIndex((text) => text.startsWith('Prawdziwa czerń'));
      expect(all[parent + 1]).toBe(`${TYPED_TEXT} — pisane, gdy blok znika`);
    });
    expect(toastTexts()).toEqual([
      'Blok, w którym pisano, zniknął z pliku. To, co wpisano, zostało jako nowy blok.',
    ]);
    // The typing goes on in the block that holds it now.
    await waitFor(() => {
      const edited = pageView.querySelector<HTMLTextAreaElement>('textarea[data-block-input]');
      expect(edited).toHaveValue(`${TYPED_TEXT} — pisane, gdy blok znika`);
      expect(edited?.dataset.blockInput).not.toBe(TYPED);
    });
  });

  it('lets a block the user takes away go, with what was typed into it', async () => {
    const { pageView, commands, texts } = await openPage();
    const before = await texts();
    typeInto(pageView, TYPED, `${TYPED_TEXT} — wyrzucane razem z blokiem`);

    // The block's own menu: Delete, with the keyboard still in the block.
    const row = pageView.querySelector<HTMLElement>(`[data-block-id="${TYPED}"]`)!;
    fireEvent.contextMenu(row.querySelector<HTMLElement>('.block-body') ?? row);
    fireEvent.click(await screen.findByRole('menuitem', { name: /Usuń/ }));

    await waitFor(async () => expect((await texts()).length).toBe(before.length - 1));
    expect(await texts()).not.toContain(`${TYPED_TEXT} — wyrzucane razem z blokiem`);
    expect(commands.some((command) => command.type === 'deleteBlock')).toBe(true);
    expect(commands.some((command) => command.type === 'insertBlockAfter')).toBe(false);
    expect(toastTexts()).toEqual([]);
  });
});
