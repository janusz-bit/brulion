import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  RpcCallError,
  type RpcMethodName,
  type PageDetail,
  type RpcTransport,
  type ShellEvent,
} from '@/rpc';
import {
  NOTEBOOK_LEAVING_EVENT,
  QUIT_CALLED_OFF_EVENT,
  QUIT_REQUESTED_EVENT,
} from '@/rpc/nativeBridge';
import { useAppStore } from '@/store/appStore';
import { unsavedDrafts } from './sessionDrafts';
import { useUnsavedSources } from './sourceSaves';

/**
 * The windows beside the main one, when another notebook is opened: a note's window saves for its
 * own, closes with it or keeps what could not be saved, and shows, reads and writes nothing of the
 * other; the quick capture and the tray's calendar start again with the other one.
 */

const PAGE = 'page-nocny2';
const FIRST = '~/Brulion';
const FIRST_NAME = 'Brulion roboczy';
const SECOND = '/home/jan/Drugi żółty';
const NOTE = '# Wspólna\n\n- Pierwsza linia\n';
const OTHER = '# Wspólna\n\n- Lista z drugiego notatnika\n';
const TYPED = 'mleko, chleb: źdźbło, ąćęłńóśźż';

const state = useAppStore.getState;
/** (`COMMANDS_ABOUT_THE_APP` and `notebook_scope.rs` are the shell's own lists.) */
const isAboutApp = (method: string) => method.startsWith('lock.');

type Label = 'main' | 'page-1' | 'quick-capture' | 'tray-calendar';

/**
 * Two notebooks, each with a note of the same name, and the shell between them and the window
 * `label`: as `NotebookWindows` in src-tauri, it refuses what the window asks about a notebook that
 * is not its own.
 */
async function twoNotebooks(label: Label) {
  const notebooks = new Map<string, RpcTransport>();
  for (const [path, content] of [
    [FIRST, NOTE],
    [SECOND, OTHER],
  ] as const) {
    const base = createMockTransport({ language: 'en', platform: 'linux' });
    await base.call('vault.open', { path });
    await base.call('page.write', { pageId: PAGE, content });
    notebooks.set(path, base);
  }
  let open = FIRST;
  let own = FIRST;
  const answered: string[] = [];
  const failing = new Set<RpcMethodName>();
  const beforeCall = { do: (_method: string): void | Promise<void> => {} };
  const transport: RpcTransport = {
    kind: 'mock',
    call: (async (method: RpcMethodName, params: never) => {
      await beforeCall.do(method);
      const follows = label === 'main' || (label !== 'page-1' && method === 'app.bootstrap');
      if (follows) own = open;
      if (!isAboutApp(method) && own !== open) {
        throw new RpcCallError('The notebook this note is in is not open', 'other_vault');
      }
      if (failing.has(method)) throw new RpcCallError('dysk pełny', 'io_error');
      if (method === 'vault.open') open = (params as { path: string }).path;
      answered.push(`${open} ${method}`);
      return notebooks.get(open)!.call(method, params);
    }) as RpcTransport['call'],
    subscribe: (listener) => {
      const stops = [...notebooks].map(([path, notebook]) =>
        notebook.subscribe((event) => {
          if (path === open) listener(event);
        }),
      );
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
        stops.forEach((stop) => stop());
      };
    },
  };
  const listeners = new Set<(event: ShellEvent) => void>();
  const shell = installShell(label);
  /** The main window opens the notebook at `path`. */
  const openInMain = (path: string) => {
    open = path;
    const event = { type: 'vault.changed', vaultPath: path, reason: 'opened' } as const;
    [...listeners].forEach((listener) => listener(event));
  };
  const opened = (path: string) => act(async () => openInMain(path));
  const tell = (event: ShellEvent) =>
    act(async () => [...listeners].forEach((listener) => listener(event)));
  const read = (path: string, pageId = PAGE) =>
    notebooks.get(path)!.call('page.read', { pageId });
  return {
    answered,
    beforeCall,
    failing,
    notebooks,
    openInMain,
    opened,
    read,
    shell,
    tell,
    transport,
  };
}

/** What this window tells the shell of the desktop app, and what that sends here. */
function installShell(label: Label) {
  const callbacks = new Map<number, (payload: unknown) => void>();
  const listeners = new Map<string, number>();
  const commands: Array<{ command: string; args: Record<string, unknown> }> = [];
  let nextId = 1;
  Object.assign(window, {
    __TAURI_INTERNALS__: {
      metadata: { currentWindow: { label }, currentWebview: { label } },
      invoke: async (command: string, args: Record<string, unknown> = {}) => {
        if (command === 'plugin:event|listen') {
          listeners.set(String(args.event), Number(args.handler));
          return nextId++;
        }
        commands.push({ command, args });
        // A window that is told to close asks the page first, as when its button is pressed.
        if (command === 'plugin:window|close') setTimeout(() => void emit('tauri://close-requested'));
        return null;
      },
      transformCallback: (callback: (payload: unknown) => void) => {
        callbacks.set(nextId, callback);
        return nextId++;
      },
      unregisterCallback: (id: number) => callbacks.delete(id),
      convertFileSrc: (path: string) => path,
    },
    __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => {} },
  });
  const emit = async (event: string, payload: unknown = null) => {
    await waitFor(() => expect(listeners.has(event)).toBe(true));
    await act(async () => {
      callbacks.get(listeners.get(event)!)!({ event, id: 1, payload });
    });
  };
  const sent = (command: string) =>
    commands.filter((one) => one.command === command).map((one) => one.args);
  return { emit, sent };
}

/** Longer than an answer of the shell takes here. */
const settle = () =>
  act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 50));
  });

/** The block that reads `text`. (The spell checker may have split it with its marks.) */
function blockOf(text: string): HTMLElement {
  const rows = [...document.querySelectorAll<HTMLElement>('[data-block-id]')];
  const row = rows.find((one) => one.querySelector('.block-content')?.textContent === text);
  if (!row) throw new Error(`no block reads "${text}"`);
  return row;
}

function openBlock(text: string): HTMLTextAreaElement {
  const row = blockOf(text);
  fireEvent.click(row.querySelector<HTMLElement>('.block-content')!);
  return row.querySelector<HTMLTextAreaElement>('textarea[data-block-input]')!;
}

function typeInto(field: HTMLInputElement | HTMLTextAreaElement, text: string) {
  act(() => field.focus());
  fireEvent.change(field, { target: { value: text } });
}

/** What the window shows, with what its fields hold. */
const onScreen = () =>
  [
    document.body.textContent,
    ...[...document.querySelectorAll<HTMLInputElement>('input, textarea')].map((el) => el.value),
  ].join('\n');

/** `password`: the note is an encrypted one, and open. */
async function openNoteWindow(password?: string) {
  const app = await twoNotebooks('page-1');
  const first = app.notebooks.get(FIRST)!;
  await first.call('page.setProperty', { pageId: PAGE, key: 'stan', value: 'otwarte' });
  const { pageId } = password
    ? await first.call('encryption.encryptNote', { pageId: PAGE, password })
    : { pageId: PAGE };
  render(
    <App
      client={new BrulionClient(app.transport)}
      windowKindOverride="page"
      windowPageIdOverride={pageId}
    />,
  );
  await waitFor(() => blockOf('Pierwsza linia'));
  await waitFor(() => expect(state().ready).toBe(true));
  const isClosed = () => app.shell.sent('plugin:window|destroy').length > 0;
  return { ...app, isClosed };
}

async function openFollower(kind: 'quick-capture' | 'tray-calendar') {
  const app = await twoNotebooks(kind);
  render(<App client={new BrulionClient(app.transport)} windowKindOverride={kind} />);
  await waitFor(() => expect(state().ready).toBe(true));
  await settle();
  return app;
}

beforeEach(() => {
  window.localStorage.clear();
  state().dispose();
});

afterEach(() => {
  useUnsavedSources.getState().answer(false);
  cleanup();
  state().dispose();
  useAppStore.setState(useAppStore.getInitialState(), true);
  delete (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
    .__TAURI_EVENT_PLUGIN_INTERNALS__;
  vi.restoreAllMocks();
});

const openSource = async () => {
  fireEvent.click(screen.getByRole('tab', { name: 'Source' }));
  return screen.findByLabelText<HTMLTextAreaElement>('Page Markdown source');
};
const row = () => {
  fireEvent.click(screen.getByTestId('outliner-append-trigger'));
  return screen.getByTestId<HTMLTextAreaElement>('outliner-append-input');
};
/** What a note is typed into, and where the text of it goes. */
const lastLine = ({ content }: PageDetail) => content.trim().split('\n').at(-1)?.replace(/^- /, '');
type Field = HTMLInputElement | HTMLTextAreaElement;
const FIELDS: Array<
  [string, () => Field | Promise<Field>, (page: PageDetail) => string | undefined]
> = [
  ['a block', () => openBlock('Pierwsza linia'), lastLine],
  ['a new block', row, lastLine],
  [
    'the title',
    () => screen.getByLabelText<HTMLInputElement>('Page title'),
    (page) => page.title,
  ],
  [
    'a property',
    () => {
      if (!screen.queryByTestId('page-properties')) {
        fireEvent.click(screen.getByTestId('page-properties-toggle'));
      }
      fireEvent.click(screen.getByTestId('typed-prop-input-stan'));
      return screen.getByTestId<HTMLInputElement>('typed-prop-input-stan');
    },
    (page) => page.properties.find(({ key }) => key === 'stan')?.value,
  ],
  ['the Source', openSource, lastLine],
];

describe('a note in a window of its own, when another notebook is opened', () => {
  const away = () => screen.findByTestId('page-window-away');

  it.each(FIELDS)('saves %s being typed before its own is left', async (_name, open, inNote) => {
    const app = await openNoteWindow();
    typeInto(await open(), TYPED);
    const other = await app.read(SECOND);

    await app.shell.emit(NOTEBOOK_LEAVING_EVENT, { id: 7 });
    await waitFor(() => expect(app.shell.sent('notebook_window_saved')).toEqual([{ id: 7 }]));
    expect(inNote(await app.read(FIRST))).toBe(TYPED);
    // (The notebook may stay, when the other one cannot be opened.) A new block is a block by now.
    await waitFor(() => expect(onScreen()).toContain(TYPED));

    await app.opened(SECOND);
    await waitFor(() => expect(app.isClosed()).toBe(true));
    expect(await app.read(SECOND)).toEqual(other);
    expect(app.answered.filter((call) => call.startsWith(SECOND))).toEqual([]);
  });

  it('closes with its notebook, and the main window says so', async () => {
    const app = await openNoteWindow();
    await app.opened(SECOND);
    await waitFor(() => expect(app.isClosed()).toBe(true));
    const message = `Windows with notes from “${FIRST_NAME}” were closed together with that notebook.`;
    expect(app.shell.sent('plugin:event|emit_to')).toEqual([
      {
        target: { kind: 'AnyLabel', label: 'main' },
        event: 'brulion:event',
        payload: {
          type: 'toast',
          tone: 'neutral',
          id: expect.stringMatching(/^note-windows-closed-/),
          message,
        },
      },
    ]);
  });

  it('answers also when nothing could be saved', async () => {
    const app = await openNoteWindow();
    typeInto(openBlock('Pierwsza linia'), TYPED);
    app.failing.add('editor.command');
    await app.shell.emit(NOTEBOOK_LEAVING_EVENT, { id: 8 });
    await waitFor(() => expect(app.shell.sent('notebook_window_saved')).toEqual([{ id: 8 }]));
    expect((await app.read(FIRST)).content).toBe(NOTE);
  });

  it.each(FIELDS)(
    'keeps %s that could not be saved, and saves it once its notebook is open again',
    async (_name, open, inNote) => {
      const app = await openNoteWindow();
      const field = await open();
      typeInto(field, TYPED);
      const other = await app.read(SECOND);
      await app.opened(SECOND);

      const banner = await away();
      expect(banner).toHaveTextContent(
        `This note is in the notebook “${FIRST_NAME}”, which is not open now. Your unsaved text stays`,
      );
      const writeText = vi.fn(async (_text: string) => {});
      Object.assign(navigator, { clipboard: { writeText } });
      fireEvent.click(within(banner).getByRole('button', { name: 'Copy the text' }));
      await waitFor(() => expect(writeText.mock.calls).toEqual([[TYPED]]));

      // The field stays as it is, whatever takes the focus from it, and takes nothing more.
      fireEvent.blur(field);
      expect(field.closest('[inert]')).not.toBeNull();
      expect(field).not.toHaveFocus();
      expect(screen.getByTestId('page-window-return-btn')).toBeDisabled();
      // The other notebook changes: its note of the same name is not shown here.
      await app.tell({ type: 'vault.changed', vaultPath: SECOND, reason: 'pages' });
      await app.tell({ type: 'navigate', target: { destination: 'page', pageId: 'page-tauri' } });
      await settle();
      expect(field).toHaveValue(TYPED);
      expect(field.isConnected).toBe(true);
      expect(state().activePage?.content).toBe(NOTE);
      expect(app.isClosed()).toBe(false);
      expect(app.answered.filter((call) => call.startsWith(SECOND))).toEqual([]);
      expect(await app.read(SECOND)).toEqual(other);

      await app.opened(FIRST);
      await waitFor(() => expect(screen.queryByTestId('page-window-away')).toBeNull());
      await waitFor(async () => expect(inNote(await app.read(FIRST))).toBe(TYPED));
      await settle();
      expect(app.isClosed()).toBe(false);
      expect(field.closest('[inert]')).toBeNull();
      // From here on it is a window like before.
      await app.opened(SECOND);
      await waitFor(() => expect(app.isClosed()).toBe(true));
      expect(await app.read(SECOND)).toEqual(other);
    },
  );

  /** A new block that was left and not saved: a message is all that has it. */
  const leaveInMessage = async (app: Awaited<ReturnType<typeof openNoteWindow>>) => {
    app.failing.add('editor.command');
    const field = row();
    typeInto(field, TYPED);
    fireEvent.blur(field);
    await screen.findByText(new RegExp(`Could not save .*${TYPED}`));
  };
  const isHeldBy = {
    'a block': async () => typeInto(openBlock('Pierwsza linia'), TYPED),
    'the Source': async () => typeInto(await openSource(), TYPED),
    'a message': leaveInMessage,
  };
  const question = () => screen.findByRole('alertdialog', { name: 'Unsaved changes' });

  it.each(Object.entries(isHeldBy))(
    'asks before the text that could not be saved in %s goes with the window or with the app',
    async (_name, typeText) => {
      const app = await openNoteWindow();
      await typeText(app);
      await app.opened(SECOND);
      await away();

      const answer = async (name: string) => {
        fireEvent.click(within(await question()).getByRole('button', { name }));
        await settle();
      };
      await app.shell.emit(QUIT_REQUESTED_EVENT);
      expect(await question()).toHaveTextContent('The notebook it belongs to is not open now');
      expect(app.shell.sent('quit_hold')).toHaveLength(1);
      await answer('Keep editing');
      expect(app.shell.sent('quit_app')).toHaveLength(0);
      expect(app.shell.sent('quit_request')).toHaveLength(0);
      expect(onScreen()).toContain(TYPED);

      await app.shell.emit('tauri://close-requested');
      await question();
      // (The shell closes a window whose page says nothing.)
      expect(app.shell.sent('window_hold')).toHaveLength(1);
      await answer('Keep editing');
      expect(app.isClosed()).toBe(false);

      // Told to go, it is not asked about once more when the app asks every window again.
      await app.shell.emit(QUIT_REQUESTED_EVENT);
      await answer('Discard');
      expect(app.shell.sent('quit_request')).toHaveLength(1);
      await app.shell.emit(QUIT_REQUESTED_EVENT);
      await waitFor(() => expect(app.shell.sent('quit_app')).toHaveLength(1));
      // Closing this window by its own button while the quit still waits on another window asks again.
      await app.shell.emit('tauri://close-requested');
      expect(await question()).toHaveTextContent('The notebook it belongs to is not open now');
      expect(app.shell.sent('window_hold')).toHaveLength(2);
      await answer('Discard');
      await waitFor(() => expect(app.isClosed()).toBe(true));
    },
  );

  describe('told to go without its text by a quit that another window holds', () => {
    /** The window asked, and heard "Discard"; the quit goes on with the windows that still ask. */
    const letGo = async () => {
      const app = await openNoteWindow();
      typeInto(openBlock('Pierwsza linia'), TYPED);
      await app.opened(SECOND);
      await away();
      const answer = async (name: string) => {
        fireEvent.click(within(await question()).getByRole('button', { name }));
        await settle();
      };
      await app.shell.emit(QUIT_REQUESTED_EVENT);
      await answer('Discard');
      expect(app.shell.sent('quit_request')).toHaveLength(1);
      await app.shell.emit(QUIT_REQUESTED_EVENT);
      await settle();
      expect(app.shell.sent('quit_app')).toHaveLength(1);
      expect(onScreen()).toContain(TYPED);
      return { ...app, answer };
    };

    it('is not asked twice within that quit, however often it is asked for', async () => {
      const app = await letGo();
      await app.shell.emit(QUIT_REQUESTED_EVENT);
      await settle();
      expect(app.shell.sent('quit_app')).toHaveLength(2);
      expect(screen.queryByRole('alertdialog')).toBeNull();
    });

    it.each([
      ['the next quit', QUIT_REQUESTED_EVENT],
      ['the close of the window', 'tauri://close-requested'],
    ])('asks again at %s once that quit was called off', async (_name, event) => {
      const app = await letGo();
      // ("Keep editing" in the main window, or in that of another note.)
      await app.shell.emit(QUIT_CALLED_OFF_EVENT);
      await app.shell.emit(event);
      expect(await question()).toHaveTextContent('The notebook it belongs to is not open now');
      await app.answer('Keep editing');
      expect(app.shell.sent('quit_app')).toHaveLength(1);
      expect(app.isClosed()).toBe(false);
      expect(onScreen()).toContain(TYPED);
    });

    it('asks about a text that was not saved since', async () => {
      const app = await letGo();
      // (The answer to a save that was on its way when the notebook was left.)
      act(() =>
        state().pushToast({
          id: 'draft-not-saved-99',
          message: 'Could not save: gżegżółka',
          onAction: () => {},
          durationMs: 0,
        }),
      );
      await app.shell.emit(QUIT_REQUESTED_EVENT);
      await question();
      expect(app.shell.sent('quit_app')).toHaveLength(1);
    });

    it('asks again when its notebook was open meanwhile, and the text could not be saved', async () => {
      const app = await letGo();
      app.failing.add('editor.command');
      await app.opened(FIRST);
      await waitFor(() => expect(screen.queryByTestId('page-window-away')).toBeNull());
      await settle();
      await app.opened(SECOND);
      await away();
      expect(onScreen()).toContain(TYPED);
      await app.shell.emit(QUIT_REQUESTED_EVENT);
      await question();
      expect(app.shell.sent('quit_app')).toHaveLength(1);
    });
  });

  it('asks no more about a quit that was called off in another window, and tells nobody', async () => {
    const app = await openNoteWindow();
    typeInto(openBlock('Pierwsza linia'), TYPED);
    await app.opened(SECOND);
    await away();
    await app.shell.emit(QUIT_REQUESTED_EVENT);
    await question();
    await app.shell.emit(QUIT_CALLED_OFF_EVENT);
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull());
    await settle();
    expect(app.shell.sent('plugin:event|emit')).toEqual([]);
    expect(app.shell.sent('quit_request')).toEqual([]);
    expect(onScreen()).toContain(TYPED);

    // A question about something else is none of the quit's.
    await app.shell.emit('tauri://close-requested');
    await question();
    await app.shell.emit(QUIT_CALLED_OFF_EVENT);
    await settle();
    await question();
  });

  it('asks no more once its notebook is open again: the text is saved and the window stays', async () => {
    const app = await openNoteWindow();
    typeInto(openBlock('Pierwsza linia'), TYPED);
    await app.opened(SECOND);
    await away();
    await app.shell.emit('tauri://close-requested');
    await question();

    await app.opened(FIRST);
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull());
    await waitFor(async () => expect(lastLine(await app.read(FIRST))).toBe(TYPED));
    await settle();
    expect(app.isClosed()).toBe(false);
  });

  it.each([
    ['a block', 'Block', async () => openBlock('Pierwsza linia')],
    ['the Source', 'Source', openSource],
  ])('closes when %s of an encrypted note goes with its key', async (_name, called, open) => {
    const app = await openNoteWindow('hasło żółwia');
    typeInto(await open(), TYPED);
    await app.opened(SECOND);
    await away();
    await settle();
    expect(app.isClosed()).toBe(false);
    // (Asked for on time by `useEncryptedNotesLock`: another notebook has none of its keys.)
    await act(() => state().askEncryptedNotesLock());
    await waitFor(() => expect(app.isClosed()).toBe(true));
    expect(document.querySelectorAll('[data-block-id]')).toHaveLength(0);
    // The main window says that the text is lost, and not what it was.
    const said = app.shell.sent('plugin:event|emit_to').map(({ payload }) => payload);
    expect(said).toEqual([
      expect.objectContaining({ id: expect.stringMatching(/^note-windows-closed-/) }),
      expect.objectContaining({
        tone: 'danger',
        message: expect.stringMatching(
          new RegExp(`^Your text in “${called}” .+ was not saved\\. The page is encrypted`),
        ),
      }),
    ]);
    expect(JSON.stringify(said)).not.toContain('mleko');
  });

  it('gives the block the keyboard back when its notebook is open again', async () => {
    const app = await openNoteWindow();
    const block = openBlock('Pierwsza linia');
    typeInto(block, TYPED);
    await app.opened(SECOND);
    await away();
    expect(block).not.toHaveFocus();
    await app.opened(FIRST);
    await waitFor(() => expect(screen.queryByTestId('page-window-away')).toBeNull());
    await settle();
    expect(document.activeElement).toHaveValue(TYPED);
  });

  const cell = () => screen.getByLabelText<HTMLInputElement>('Row 1, column 2');
  const openMore = async (item: string) => {
    fireEvent.click(screen.getByTestId('page-desktop-more-btn'));
    fireEvent.click(await screen.findByTestId(item));
  };
  const instruction = () => screen.getByTestId<HTMLTextAreaElement>('writing-instruction');
  const newTitle = () => screen.getByPlaceholderText<HTMLInputElement>('New page');
  const DIALOGS: Array<[string, () => Promise<void>, () => HTMLElement, string]> = [
    [
      'the table editor',
      () => openMore('page-table-editor-btn'),
      cell,
      `| Column 1 | Column 2 | Column 3 |\n| --- | --- | --- |\n|  | ${TYPED} |  |\n|  |  |  |`,
    ],
    [
      'the writing assistant',
      async () =>
        act(async () => {
          useAppStore.setState({
            aiConfig: { ...state().aiConfig, provider: 'openai', hasApiKey: true },
            aiConfigHydrated: true,
          });
          state().openWritingDialog({ pageId: PAGE, sourceText: 'Pierwsza linia', scope: 'block' });
        }),
      instruction,
      TYPED,
    ],
    [
      'a note to be made of a passage',
      async () => {
        await openMore('page-composer-btn');
        fireEvent.click(await screen.findByRole('tab', { name: /Extract/ }));
      },
      newTitle,
      TYPED,
    ],
  ];

  it.each(DIALOGS)(
    'keeps what is typed in %s, and has it there when its notebook is open again',
    async (_name, open, field, text) => {
      const app = await openNoteWindow();
      await open();
      fireEvent.change(field(), { target: { value: TYPED } });
      await app.opened(SECOND);

      const banner = await away();
      expect(app.isClosed()).toBe(false);
      expect(document.querySelector('[aria-modal="true"]')).toBeNull();
      const writeText = vi.fn(async (_text: string) => {});
      Object.assign(navigator, { clipboard: { writeText } });
      fireEvent.click(within(banner).getByRole('button', { name: 'Copy the text' }));
      await waitFor(() => expect(writeText.mock.calls).toEqual([[text]]));

      await app.opened(FIRST);
      await waitFor(() => expect(screen.queryByTestId('page-window-away')).toBeNull());
      await settle();
      expect(field()).toHaveValue(TYPED);
    },
  );

  describe('with a table typed for an encrypted note', () => {
    const PASSWORD = 'hasło żółwia';
    /** Another notebook is opened, and the shell has none of the note's keys any more. */
    const leaveWithTable = async () => {
      const app = await openNoteWindow(PASSWORD);
      const { id, title } = state().activePage!;
      await openMore('page-table-editor-btn');
      fireEvent.change(cell(), { target: { value: TYPED } });
      await app.opened(SECOND);
      const banner = await away();
      await app.notebooks.get(FIRST)!.call('encryption.lockNote', {});
      await act(() => state().askEncryptedNotesLock());
      await settle();
      return { ...app, banner, id, title };
    };

    it('stays, says what it holds and how to get at it, and has the table after the unlock', async () => {
      const app = await leaveWithTable();
      expect(app.isClosed()).toBe(false);
      expect(app.banner).toHaveTextContent(
        'Your unsaved work for a locked note stays in this window. Open that notebook again and unlock the note to go on with it.',
      );
      expect(app.banner).not.toHaveTextContent(app.title);
      expect(within(app.banner).queryByRole('button')).toBeNull();
      expect(onScreen()).not.toContain(TYPED);

      await app.shell.emit('tauri://close-requested');
      const asked = await question();
      expect(asked).toHaveTextContent('Your table for a locked note is not saved.');
      expect(asked).not.toHaveTextContent(app.title);
      fireEvent.click(within(asked).getByRole('button', { name: 'Keep editing' }));
      await settle();
      expect(app.isClosed()).toBe(false);

      await app.opened(FIRST);
      await waitFor(() => expect(screen.queryByTestId('page-window-away')).toBeNull());
      await waitFor(() => expect(state().activePage?.unlocked).toBe(false));
      await settle();
      expect(onScreen()).not.toContain(TYPED);
      await act(() => state().unlockEncryptedNote(app.id, PASSWORD));
      await waitFor(() => expect(cell()).toHaveValue(TYPED));
      // Nothing of it went to a notebook meanwhile.
      expect(JSON.stringify(await app.read(FIRST, app.id))).not.toContain(TYPED);
      expect(app.answered.filter((call) => /page\.(write|insert)|editor\.command/.test(call))).toEqual([]);
    });

    it('closes once a lock of the app takes the table', async () => {
      const app = await leaveWithTable();
      expect(app.isClosed()).toBe(false);
      await app.tell({ type: 'lock.changed', locked: true });
      await waitFor(() => expect(app.isClosed()).toBe(true));
    });
  });

  it('closes with a dialog in which nothing was typed', async () => {
    const app = await openNoteWindow();
    await openMore('page-table-editor-btn');
    expect(cell()).toBeVisible();
    await app.opened(SECOND);
    await waitFor(() => expect(app.isClosed()).toBe(true));
  });

  /** What the writing assistant wrote, and could not be put into the note. */
  const leaveAnswerInMessage = async (app: Awaited<ReturnType<typeof openNoteWindow>>) => {
    app.failing.add('editor.command');
    const { blockId } = blockOf('Pierwsza linia').dataset;
    fireEvent.click(screen.getByTestId(`block-actions-${blockId}`));
    fireEvent.click(await screen.findByTestId('block-menu-ai-writing'));
    await waitFor(() => expect(state().writingDialog).not.toBeNull());
    act(() => {
      state().writingDialog!.onApplyInsertBelow!(TYPED);
      state().closeWritingDialog();
    });
    await screen.findByText('dysk pełny');
  };

  it.each([
    ['a text that was typed', leaveInMessage],
    ['an answer of the writing assistant', leaveAnswerInMessage],
  ])('stays when its message holds %s, until that is closed', async (_name, leave) => {
    const app = await openNoteWindow();
    await leave(app);
    await app.opened(SECOND);
    const banner = await away();
    await settle();
    expect(within(banner).queryByRole('button')).toBeNull();
    expect(app.isClosed()).toBe(false);
    act(() => state().toasts.forEach(({ id }) => state().dismissToast(id)));
    await waitFor(() => expect(app.isClosed()).toBe(true));
  });

  it('closes when another notebook was opened before it had started', async () => {
    const app = await twoNotebooks('page-1');
    app.beforeCall.do = (method) => {
      if (method === 'tree.list') app.openInMain(SECOND);
    };
    render(
      <App
        client={new BrulionClient(app.transport)}
        windowKindOverride="page"
        windowPageIdOverride={PAGE}
      />,
    );
    await waitFor(() => expect(app.shell.sent('plugin:window|destroy')).toHaveLength(1));
    expect(app.answered.filter((call) => call.startsWith(SECOND))).toEqual([]);
  });
});

describe('the quick capture, when another notebook is opened', () => {
  const field = () => screen.getByTestId<HTMLTextAreaElement>('capture-textarea');
  const save = () => fireEvent.click(screen.getByTestId('capture-save-btn'));

  it('keeps what is typed for the one it was typed in, and saves it there', async () => {
    const app = await openFollower('quick-capture');
    typeInto(field(), TYPED);
    await app.opened(SECOND);
    await waitFor(() => expect(state().ready).toBe(true));
    expect(state().vaultPath).toBe(SECOND);
    expect(field()).toHaveValue('');
    await app.opened(FIRST);
    await waitFor(() => expect(state().ready).toBe(true));
    expect(field()).toHaveValue(TYPED);
    save();
    await waitFor(() => expect(field()).toHaveValue(''));
    expect(app.answered.filter((call) => call.endsWith('journal.capture'))).toEqual([
      `${FIRST} journal.capture`,
    ]);
  });

  it.each(['deleted', 'created'] as const)('forgets the draft of one that was %s', async (reason) => {
    const app = await openFollower('quick-capture');
    typeInto(field(), TYPED);
    await app.opened(SECOND);
    await waitFor(() => expect(state().ready).toBe(true));
    await app.tell({ type: 'vault.changed', vaultPath: FIRST, reason });
    await app.opened(FIRST);
    await waitFor(() => expect(state().ready).toBe(true));
    expect(field()).toHaveValue('');
    expect(JSON.stringify({ ...window.localStorage })).not.toContain(TYPED);
  });

  it('saves nothing before the other one is read, and then once', async () => {
    const app = await openFollower('quick-capture');
    let answer = () => {};
    app.beforeCall.do = (method) => {
      if (method !== 'tree.list') return undefined;
      app.beforeCall.do = () => undefined;
      return new Promise<void>((resolve) => (answer = resolve));
    };
    await app.opened(SECOND);
    expect(state().ready).toBe(false);
    typeInto(field(), TYPED);
    fireEvent.click(screen.getByTestId('capture-target-task'));
    const added = () => app.answered.filter((call) => call.endsWith('tasks.add'));
    save();
    await settle();
    expect(added()).toEqual([]);
    expect(screen.getByTestId('capture-error')).toHaveTextContent('The notebook is not open yet.');
    await act(async () => answer());
    await waitFor(() => expect(state().ready).toBe(true));
    expect(screen.queryByTestId('capture-error')).toBeNull();
    expect(field()).toHaveValue(TYPED);
    save();
    await waitFor(() => expect(field()).toHaveValue(''));
    expect(added()).toEqual([`${SECOND} tasks.add`]);
  });

  it('still says that another notebook was opened once that one is read', async () => {
    const app = await openFollower('quick-capture');
    fireEvent.click(screen.getByTestId('capture-target-page'));
    typeInto(field(), `Zakupy\n${TYPED}`);
    let answer = () => {};
    let step: 'page' | 'open' | 'read' = 'page';
    app.beforeCall.do = (method) => {
      if (method === 'page.create') step = 'open';
      else if (step === 'open') {
        step = 'read';
        app.openInMain(SECOND);
      } else if (step === 'read' && method === 'settings.get') {
        // (The other notebook takes its time.)
        return new Promise<void>((resolve) => (answer = resolve));
      }
      return undefined;
    };
    save();
    const said = /^Another notebook was opened before this was saved\./;
    await screen.findByText(said);
    expect(state().ready).toBe(false);
    app.beforeCall.do = () => undefined;
    await act(async () => answer());
    await waitFor(() => expect(state().ready).toBe(true));
    expect(screen.getByText(said)).toBeInTheDocument();
  });

  it('reads the notebook again when that failed and the text is to be saved', async () => {
    const app = await openFollower('quick-capture');
    app.failing.add('tree.list');
    await app.opened(SECOND);
    await waitFor(() => expect(state().error).not.toBeNull());
    app.failing.clear();
    typeInto(field(), TYPED);
    save();
    await waitFor(() => expect(state().ready).toBe(true));
    expect(field()).toHaveValue(TYPED);
    save();
    await waitFor(() => expect(field()).toHaveValue(''));
    expect(app.answered).toContain(`${SECOND} journal.capture`);
  });

  it('keeps the draft of one that was only taken off the list', async () => {
    const app = await openFollower('quick-capture');
    typeInto(field(), TYPED);
    await app.tell({ type: 'vault.changed', vaultPath: FIRST, reason: 'closed' });
    await app.tell({ type: 'vault.changed', vaultPath: FIRST, reason: 'removed' });
    await app.opened(SECOND);
    await waitFor(() => expect(state().ready).toBe(true));
    expect(field()).toHaveValue('');
    await app.opened(FIRST);
    await waitFor(() => expect(state().ready).toBe(true));
    expect(field()).toHaveValue(TYPED);
  });

  it('forgets the draft of the open one when that is deleted, and shows the next', async () => {
    const app = await openFollower('quick-capture');
    typeInto(field(), TYPED);
    // (As the shell tells it: closed, deleted, and the next one opened.)
    await app.tell({ type: 'vault.changed', vaultPath: FIRST, reason: 'closed' });
    await app.tell({ type: 'vault.changed', vaultPath: FIRST, reason: 'deleted' });
    await app.opened(SECOND);
    await waitFor(() => expect(state().ready).toBe(true));
    expect(state().vaultPath).toBe(SECOND);
    expect(field()).toHaveValue('');
    expect(unsavedDrafts()).toEqual([]);
    expect(JSON.stringify({ ...window.localStorage })).not.toContain(TYPED);
  });

  it('puts no half of a page into the other one, and says why', async () => {
    const app = await openFollower('quick-capture');
    fireEvent.click(screen.getByTestId('capture-target-page'));
    typeInto(field(), `Zakupy\n${TYPED}`);
    let isMade = false;
    app.beforeCall.do = (method) => {
      // The page is made, and before its text is written the main window opens the other notebook.
      if (isMade) app.openInMain(SECOND);
      isMade = method === 'page.create';
    };
    save();
    await screen.findByText(/^Another notebook was opened before this was saved\./);
    await waitFor(() => expect(state().ready).toBe(true));
    expect(state().vaultPath).toBe(SECOND);
    expect(app.answered.filter((call) => call.endsWith('page.write'))).toEqual([]);
    expect(field()).toHaveValue('');
    await app.opened(FIRST);
    await waitFor(() => expect(field()).toHaveValue(`Zakupy\n${TYPED}`));
    const tree = await app.notebooks.get(SECOND)!.call('tree.list', {});
    expect(JSON.stringify(tree)).not.toContain('Zakupy');
  });
});

describe("the tray's calendar, when another notebook is opened", () => {
  it('shows the tasks of that one, and hides none for one done in the first', async () => {
    const app = await openFollower('tray-calendar');
    const today = state().calendarToday;
    const add = (path: string, text: string) =>
      app.notebooks.get(path)!.call('tasks.add', { text, due: today });
    await add(FIRST, 'Zadanie z pierwszego');
    await add(SECOND, 'Zadanie z drugiego');
    await act(async () => state().refreshCoreData());
    await screen.findByText('Zadanie z pierwszego');

    await app.opened(SECOND);
    await screen.findByText('Zadanie z drugiego');
    expect(screen.queryByText('Zadanie z pierwszego')).toBeNull();
    expect(state().vaultPath).toBe(SECOND);
  });
});

describe('the main window, when it opens another notebook', () => {
  const start = async () => {
    const app = await twoNotebooks('main');
    await app.notebooks
      .get(FIRST)!
      .call('page.setProperty', { pageId: PAGE, key: 'stan', value: 'nowe' });
    render(<App client={new BrulionClient(app.transport)} />);
    await screen.findByTestId('journal-view');
    await act(async () => state().openPage(PAGE));
    await waitFor(() => blockOf('Pierwsza linia'));
    return app;
  };
  const openSecond = () => act(async () => void (await state().openVault(SECOND)));
  const copyFrom = async (message: RegExp) => {
    const writeText = vi.fn(async (_text: string) => {});
    Object.assign(navigator, { clipboard: { writeText } });
    const toast = (await screen.findByText(message)).closest<HTMLElement>('[role="status"]')!;
    fireEvent.click(within(toast).getByRole('button', { name: 'Copy' }));
    await waitFor(() => expect(writeText).toHaveBeenCalled());
    return writeText.mock.calls[0]![0];
  };

  it.each(FIELDS)('saves %s being typed in the one it is of', async (_name, open, inNote) => {
    const app = await start();
    typeInto(await open(), TYPED);
    const other = await app.read(SECOND);
    await openSecond();
    expect(inNote(await app.read(FIRST))).toBe(TYPED);
    expect(await app.read(SECOND)).toEqual(other);
  });

  it.each(FIELDS.slice(0, 2))(
    'says %s that could not be saved, and writes it into no other note',
    async (_name, open) => {
      const app = await start();
      typeInto(await open(), TYPED);
      app.failing.add('editor.command');
      app.beforeCall.do = (method) => {
        if (method === 'vault.open') app.failing.clear();
      };
      await openSecond();
      await settle();
      expect((await app.read(SECOND)).content).toBe(OTHER);
      expect((await app.read(FIRST)).content).toBe(NOTE);
      expect(await copyFrom(/The notebook it belongs to is not open now/)).toBe(TYPED);
    },
  );

  // (A Source text that cannot be saved is asked about before: `SourceNotSaved.test.tsx`.)
  const openDay = async () => {
    await act(async () => state().updateSettings({ editorSourceMode: true }));
    await act(async () => state().navigate({ destination: 'journal' }));
    return waitFor(() => {
      const day = document.querySelector<HTMLTextAreaElement>('.journal-day__source');
      expect(day).toBeEnabled();
      return day!;
    });
  };
  it.each([
    ['the Source of a page', openSource],
    ['a day of the journal in Source mode', openDay],
  ])('says %s typed while the other one was opening', async (_name, open) => {
    const app = await start();
    const field = await open();
    const id = field.dataset.testid!.replace('journal-day-source-', '');
    const pageId = id === 'source-editor' ? PAGE : id;
    const read = (path: string) => app.read(path, pageId);
    const [mine, other] = [await read(FIRST), await read(SECOND)];
    app.beforeCall.do = (method) => {
      if (method === 'vault.open') typeInto(field, TYPED);
    };
    await openSecond();
    await settle();
    expect(await read(SECOND)).toEqual(other);
    expect(await read(FIRST)).toEqual(mine);
    expect(await copyFrom(/The notebook it belongs to is not open now/)).toBe(TYPED);
  });

  it('says a title typed while the other one was opening', async () => {
    const app = await start();
    const other = await app.read(SECOND);
    app.beforeCall.do = (method) => {
      if (method !== 'vault.open') return;
      fireEvent.change(screen.getByLabelText('Page title'), { target: { value: TYPED } });
    };
    await openSecond();
    await settle();
    expect(await app.read(SECOND)).toEqual(other);
    expect(
      await copyFrom(/^Could not save your text in “page-nocny2” \(mleko.+ The notebook it belongs/),
    ).toBe(TYPED);
  });
});
