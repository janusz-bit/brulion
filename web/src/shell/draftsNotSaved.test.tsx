import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  RpcCallError,
  type DrawingElementDto,
  type RpcTransport,
} from '@/rpc';
import { QUIT_CALLED_OFF_EVENT, QUIT_REQUESTED_EVENT } from '@/rpc/nativeBridge';
import { useAppStore } from '@/store/appStore';
import { installShell, removeShell } from '@/test/desktopShell';
import { flushActiveEdits } from './draftFlush';
import {
  clearPageCommentDraft,
  deleteDrawingDraft,
  draftsToAskAbout,
  hideSecretSessionDrafts,
  keepDraftsAgain,
  letGoOfDrafts,
  listDrawingDrafts,
  putDrawingDraft,
  setPageCommentDraft,
  setPdfAttachmentAnnotationDraft,
  setPdfCiteDraft,
  setTableDraft,
  showSecretSessionDrafts,
  unsavedDrafts,
  upsertPdfNoteCardDraft,
  type DrawingDraft,
  type PageCommentDraft,
} from './sessionDrafts';

/**
 * Work that is in no file yet (a drawing, a comment, a table, a note on a PDF) is in the window's
 * memory alone: whoever ends the window, or takes the work's keys away, asks about it first.
 */

const PAGE = 'page-nocny2';
const SECOND = '/home/jan/Drugi żółty';
const TYPED = 'Dopisane: źdźbło, ąćęłńóśźż';

const state = useAppStore.getState;

const STROKE = {
  id: 'kreska',
  kind: 'freedraw',
  x: 0,
  y: 0,
  width: 10,
  height: 10,
  strokeColor: 'var(--brulion-fg)',
  strokeWidth: 2,
  points: [
    { x: 0, y: 0 },
    { x: 10, y: 10 },
  ],
} as DrawingElementDto;

function draw(draftId: string, about: Partial<DrawingDraft> = {}) {
  const baseline = {
    width: 800,
    height: 600,
    elements: [],
    paper: 'blank' as const,
    paperSpacing: 24,
    backdropKey: '',
    darkBacking: null,
  };
  putDrawingDraft({
    draftId,
    vaultPath: state().vaultPath,
    activeDrawingPath: null,
    startedNew: true,
    insertTargetPageId: null,
    insertChoice: null,
    secret: false,
    filePath: 'assets/rysunek.svg',
    format: 'svg',
    width: 800,
    height: 600,
    darkBacking: false,
    paper: 'blank',
    paperSpacing: 24,
    backdrop: null,
    history: [[], [STROKE]],
    historyIndex: 1,
    textDraft: '',
    zoom: 1,
    pan: { x: 0, y: 0 },
    baseline,
    diskPath: null,
    diskBaseline: null,
    diskHash: null,
    ...about,
  });
}

const EMPTY_COMMENT: PageCommentDraft = {
  author: '',
  quote: '',
  body: '',
  selectionTarget: null,
  filterTargetDismissed: false,
  replyingToId: null,
  replyBody: '',
};
const comment = (pageId: string, about: Partial<PageCommentDraft>, vault = state().vaultPath) =>
  setPageCommentDraft(vault, pageId, { ...EMPTY_COMMENT, ...about });
const table = (pageId: string, secret = false) =>
  setTableDraft(state().vaultPath, pageId, { headers: ['Ilość'], rows: [['dwa']], secret });

async function open(kind: 'page' | null = null) {
  const base = createMockTransport({ language: 'en', platform: 'linux' });
  const file = { isWritable: true };
  const transport: RpcTransport = {
    ...base,
    call: (async (method: string, params: unknown) => {
      if (method === 'page.write' && !file.isWritable) {
        throw new RpcCallError('No space left on device', 'io_error');
      }
      return (base.call as (m: string, p: unknown) => Promise<unknown>)(method, params);
    }) as RpcTransport['call'],
  };
  const shell = installShell(kind ? 'page-1' : 'main');
  render(
    <App
      client={new BrulionClient(transport)}
      windowKindOverride={kind}
      windowPageIdOverride={kind ? PAGE : null}
    />,
  );
  await screen.findByTestId(kind ? 'page-window-shell' : 'journal-view');
  await waitFor(() => expect(state().ready).toBe(true));
  return { base, file, shell };
}

const question = () => screen.findByRole('alertdialog', { name: 'Unsaved changes' });
const told = async () =>
  within(await question())
    .queryAllByTestId('unsaved-draft')
    .map((line) => line.textContent);
const isAsked = () => screen.queryByRole('alertdialog') !== null;
const answer = async (name: 'Discard' | 'Keep editing') => {
  fireEvent.click(within(await question()).getByRole('button', { name }));
  await waitFor(() => expect(isAsked()).toBe(false));
};
const settle = () =>
  act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 50));
  });
const quits = (commands: string[]) => commands.filter((command) => command.startsWith('quit_'));

beforeEach(() => {
  window.localStorage.clear();
  state().dispose();
});

afterEach(() => {
  cleanup();
  state().dispose();
  useAppStore.setState(useAppStore.getInitialState(), true);
  removeShell();
  vi.restoreAllMocks();
});

describe('unsavedDrafts', () => {
  const kinds = () => unsavedDrafts().map(({ kind }) => kind);

  it('names every draft with something in it, of every notebook', () => {
    expect(unsavedDrafts()).toEqual([]);
    draw('nowy', { vaultPath: '/A' });
    draw('z pliku', { vaultPath: '/B', activeDrawingPath: 'assets/Żółw.svg' });
    comment('Ogród.md', { body: 'Czy grab?' }, '/A');
    comment('Ogród.md', { replyBody: 'Grab.' }, '/B');
    table('Lista.md');
    expect(
      unsavedDrafts().map(({ kind, vaultPath, file, pageId }) => [kind, vaultPath, file, pageId]),
    ).toEqual([
      ['drawing', '/A', null, null],
      ['drawing', '/B', 'assets/Żółw.svg', null],
      ['comment', '/A', null, 'Ogród.md'],
      ['comment', '/B', null, 'Ogród.md'],
      ['table', '', null, 'Lista.md'],
    ]);
  });

  it('counts no draft without anything of the user in it', () => {
    comment('Ogród.md', { author: 'Żaneta' });
    comment('Dom.md', { body: ' \n', selectionTarget: { editorBlockId: 'b1', blockId: null } });
    setPdfAttachmentAnnotationDraft('/A', 'umowa.pdf', { author: 'Żaneta', text: ' ' });
    setPdfCiteDraft('/A', 'umowa.pdf', '  ');
    expect(unsavedDrafts()).toEqual([]);
  });

  it('is one for a PDF, whatever is written about it', () => {
    const card = { page: 1, anchor: { x: 0.1, y: 0.2 }, text: 'Źródło?', color: 'blue' as const };
    upsertPdfNoteCardDraft('/A', 'umowa.pdf', { ...card, open: true });
    setPdfCiteDraft('/A', 'umowa.pdf', 'cytat');
    setPdfAttachmentAnnotationDraft('/A', 'umowa.pdf', { author: '', text: 'uwaga' });
    setPdfCiteDraft('/A', 'faktura.pdf', 'cytat');
    expect(unsavedDrafts().map(({ kind, file }) => [kind, file])).toEqual([
      ['pdfNote', 'umowa.pdf'],
      ['pdfNote', 'faktura.pdf'],
    ]);
    // A part of it that is written after the user let go of the rest is asked about.
    letGoOfDrafts();
    expect(draftsToAskAbout()).toEqual([]);
    setPdfCiteDraft('/A', 'umowa.pdf', 'dłuższy cytat');
    expect(draftsToAskAbout().map(({ file }) => file)).toEqual(['umowa.pdf']);
  });

  it('counts what a lock hides, without its name, until the note is unlocked', () => {
    const note = { vaultPath: '', pageId: 'Tajna żółta.md' };
    draw('tajny', { vaultPath: '', insertTargetPageId: note.pageId, secret: true });
    comment(note.pageId, { body: 'tajne', touchedUnlockedSecret: true });
    table(note.pageId, true);
    hideSecretSessionDrafts(note);
    expect(kinds().sort()).toEqual(['comment', 'drawing', 'table']);
    for (const { file, hidden, pageId, secret } of unsavedDrafts()) {
      expect({ file, hidden, pageId, secret }).toEqual({
        file: null,
        hidden: true,
        pageId: null,
        secret: true,
      });
    }
    showSecretSessionDrafts(note);
    expect(unsavedDrafts().map(({ hidden, pageId }) => [hidden, pageId])).toEqual([
      [false, note.pageId],
      [false, note.pageId],
      [false, note.pageId],
    ]);
  });

  it('is asked about once: anew when it changed since, or when the window stays', () => {
    draw('rysunek');
    comment('Ogród.md', { body: 'Grab?' });
    letGoOfDrafts();
    expect(draftsToAskAbout()).toEqual([]);
    comment('Ogród.md', { body: 'Grab czy buk?' });
    expect(draftsToAskAbout().map(({ kind }) => kind)).toEqual(['comment']);
    letGoOfDrafts();
    keepDraftsAgain();
    expect(draftsToAskAbout().map(({ kind }) => kind)).toEqual(['drawing', 'comment']);
  });
});

describe('the app asked to quit', () => {
  it('asks about a stroke on the board, and keeps the board as it is', async () => {
    const { shell } = await open();
    act(() => state().openDrawingBoard());
    const canvas = await screen.findByTestId('drawing-svg-canvas');
    fireEvent.click(screen.getByTestId('drawing-tool-freedraw'));
    for (const [type, at] of [
      ['pointerdown', 30],
      ['pointermove', 80],
      ['pointermove', 130],
      ['pointerup', 130],
    ] as const) {
      const event = new MouseEvent(type, { bubbles: true, clientX: at, clientY: at });
      Object.defineProperty(event, 'pointerType', { value: 'mouse' });
      fireEvent(canvas, event);
    }
    const strokes = () =>
      screen.getByTestId('drawing-svg-canvas').querySelectorAll('[data-element-id]').length;
    expect(strokes()).toBe(1);

    await shell.emit(QUIT_REQUESTED_EVENT);
    expect(await told()).toEqual(['Your new drawing is not saved.']);
    expect(quits(shell.commands)).toEqual(['quit_hold']);
    await answer('Keep editing');
    await settle();
    expect(quits(shell.commands)).toEqual(['quit_hold']);
    expect(strokes()).toBe(1);
    expect(screen.getByTestId('drawing-unsaved-badge')).toBeVisible();

    // The next quit asks anew, and goes once the user lets go of the stroke.
    await shell.emit(QUIT_REQUESTED_EVENT);
    await answer('Discard');
    await waitFor(() =>
      expect(quits(shell.commands)).toEqual(['quit_hold', 'quit_hold', 'quit_request']),
    );
    // The shell asks every window once more: this one says nothing again.
    await shell.emit(QUIT_REQUESTED_EVENT);
    await waitFor(() => expect(quits(shell.commands).at(-1)).toBe('quit_app'));
    expect(isAsked()).toBe(false);
  });

  it('quits at once with a board that has nothing unsaved', async () => {
    const { shell } = await open();
    act(() => state().openDrawingBoard());
    await screen.findByTestId('drawing-svg-canvas');
    await shell.emit(QUIT_REQUESTED_EVENT);
    await waitFor(() => expect(quits(shell.commands)).toEqual(['quit_app']));
  });

  it('says in one question all that is lost: a Source text, a drawing, two comments, a table, a PDF', async () => {
    const { base, file, shell } = await open();
    await act(async () => {
      await state().updateSettings({ editorSourceMode: true });
      await state().openPage(PAGE);
    });
    const { title } = state().activePage!;
    const field = (await screen.findByLabelText('Page Markdown source')) as HTMLTextAreaElement;
    file.isWritable = false;
    fireEvent.change(field, { target: { value: `${field.value}\n${TYPED}` } });
    act(() => {
      draw('do strony', { insertTargetPageId: PAGE });
      draw('z pliku', { activeDrawingPath: 'assets/Żółw na łące.svg' });
      comment(PAGE, { body: 'Grab?' });
      comment('Projekty/Ogród.md', { quote: 'żywopłot' });
      table(PAGE);
      setPdfCiteDraft(state().vaultPath, 'assets/umowa.pdf', 'cytat');
    });
    await shell.emit(QUIT_REQUESTED_EVENT);
    expect(await question()).toHaveTextContent(
      `Could not save your text in “${title}”: No space left on device`,
    );
    expect(await told()).toEqual([
      `Your drawing for “${title}” is not saved.`,
      'Your drawing “Żółw na łące.svg” is not saved.',
      `Your comment on “${title}” is not saved.`,
      'Your comment on “Projekty/Ogród” is not saved.',
      `Your table for “${title}” is not saved.`,
      'Your note on “umowa.pdf” is not saved.',
    ]);

    // The text gets saved while the question is open: the rest still waits for the answer.
    file.isWritable = true;
    await act(async () => {
      await Promise.allSettled(flushActiveEdits());
    });
    await waitFor(() => expect(screen.queryByText(/^Could not save your text/)).toBeNull());
    expect((await base.call('page.read', { pageId: PAGE })).content).toContain(TYPED);
    expect(await told()).toHaveLength(6);
    await answer('Discard');
    await waitFor(() => expect(quits(shell.commands)).toEqual(['quit_hold', 'quit_request']));
  });

  it('stays once the work it asks about is saved: only an answer quits', async () => {
    const { shell } = await open();
    draw('rysunek');
    comment(PAGE, { body: 'Grab?' });
    await shell.emit(QUIT_REQUESTED_EVENT);
    expect(await told()).toHaveLength(2);
    act(() => deleteDrawingDraft('rysunek'));
    await waitFor(async () => expect(await told()).toHaveLength(1));
    act(() => clearPageCommentDraft(state().vaultPath, PAGE));
    await waitFor(() => expect(isAsked()).toBe(false));
    await settle();
    expect(quits(shell.commands)).toEqual(['quit_hold']);
    await shell.emit(QUIT_REQUESTED_EVENT);
    await waitFor(() => expect(quits(shell.commands)).toEqual(['quit_hold', 'quit_app']));
  });

  it('asks once when it is asked to quit twice', async () => {
    const { shell } = await open();
    draw('rysunek');
    await shell.emit(QUIT_REQUESTED_EVENT);
    const asked = await question();
    await shell.emit(QUIT_REQUESTED_EVENT);
    await settle();
    expect(await question()).toBe(asked);
    expect(quits(shell.commands)).toEqual(['quit_hold', 'quit_hold']);
  });

  it('keeps what was let go of when another window stays, and asks about it anew', async () => {
    const { shell } = await open();
    draw('rysunek');
    await shell.emit(QUIT_REQUESTED_EVENT);
    await answer('Discard');
    await waitFor(() => expect(quits(shell.commands)).toEqual(['quit_hold', 'quit_request']));
    // The window of a note was told to stay.
    await shell.emit(QUIT_CALLED_OFF_EVENT);
    expect(listDrawingDrafts(state().vaultPath)).toHaveLength(1);
    await shell.emit(QUIT_REQUESTED_EVENT);
    expect(await told()).toEqual(['Your new drawing is not saved.']);
  });

  it('names the notebook of a draft that was left there', async () => {
    const { shell } = await open();
    const first = state().vaultPath;
    const { name } = state().recentVaults.find(({ path }) => path === first)!;
    comment('Projekty/Ogród.md', { body: 'Grab?' });
    draw('rysunek');
    await act(async () => {
      await state().openVault(SECOND);
    });
    expect(isAsked()).toBe(false);
    expect(state().vaultPath).toBe(SECOND);
    await shell.emit(QUIT_REQUESTED_EVENT);
    expect(await told()).toEqual([
      `Your new drawing is not saved. It is in the notebook “${name}”.`,
      `Your comment on “Ogród” is not saved. It is in the notebook “${name}”.`,
    ]);
  });

  it('names nothing of a locked note, also one that locks while the question is open', async () => {
    const { shell } = await open();
    const pageId = 'Tajna żółta.md';
    draw('tajny', { insertTargetPageId: pageId, secret: true });
    comment(pageId, { body: 'tajne', touchedUnlockedSecret: true });
    await shell.emit(QUIT_REQUESTED_EVENT);
    expect(await told()).toEqual([
      'Your drawing for “Tajna żółta” is not saved.',
      'Your comment on “Tajna żółta” is not saved.',
    ]);
    act(() => void hideSecretSessionDrafts());
    await waitFor(async () =>
      expect(await told()).toEqual([
        'Your drawing for a locked note is not saved.',
        'Your comment on a locked note is not saved.',
      ]),
    );
    expect(await question()).not.toHaveTextContent('Tajna');
  });

  it('behind the lock says so without a name, and asks after the unlock', async () => {
    const { shell } = await open();
    comment('Projekty/Ogród.md', { body: 'Grab?' });
    await act(async () => {
      await state().lockVault();
    });
    await shell.emit(QUIT_REQUESTED_EVENT);
    expect(await screen.findByTestId('lock-unsaved-text')).toHaveTextContent(
      'Some of your work is not saved. Unlock Brulion to keep it.',
    );
    expect(isAsked()).toBe(false);
    expect(document.body).not.toHaveTextContent('Your comment on');
    await act(async () => {
      await state().unlockVault('brulion');
    });
    expect(await told()).toEqual(['Your comment on “Projekty/Ogród” is not saved.']);
    await answer('Keep editing');

    await act(async () => {
      await state().lockVault();
    });
    await shell.emit(QUIT_REQUESTED_EVENT);
    fireEvent.click(await screen.findByRole('button', { name: 'Discard unsaved work' }));
    await waitFor(() => expect(quits(shell.commands).at(-1)).toBe('quit_request'));
  });
});

describe('a window that closes', () => {
  const closed = (commands: string[]) =>
    commands.filter((command) => command === 'plugin:window|destroy').length;

  it("asks about the draft of a note's window, and closes when it is let go of", async () => {
    const { shell } = await open('page');
    table(PAGE);
    await shell.emit('tauri://close-requested');
    expect(await told()).toHaveLength(1);
    expect(shell.commands).toContain('window_hold');
    await answer('Keep editing');
    await settle();
    expect(closed(shell.commands)).toBe(0);
    await shell.emit('tauri://close-requested');
    await answer('Discard');
    await waitFor(() => expect(closed(shell.commands)).toBe(1));
  });

  it("asks once on the way from a note's window back to the main one", async () => {
    const { shell } = await open('page');
    table(PAGE);
    fireEvent.click(await screen.findByTestId('page-window-return-btn'));
    await answer('Discard');
    await waitFor(() => expect(shell.commands).toContain('desktop_return_to_main'));
    await shell.emit('tauri://close-requested');
    await waitFor(() => expect(closed(shell.commands)).toBe(1));
    expect(isAsked()).toBe(false);
  });

  it("keeps a note's window whose notebook is gone, and asks with the notebook's name", async () => {
    const { shell } = await open('page');
    const { recentVaults, vaultPath } = state();
    const { name } = recentVaults.find(({ path }) => path === vaultPath)!;
    table('Projekty/Ogród.md');
    act(() => useAppStore.setState({ notebookIsAway: true }));
    await screen.findByTestId('page-window-away');
    await settle();
    expect(shell.commands).not.toContain('plugin:window|close');
    await shell.emit(QUIT_REQUESTED_EVENT);
    expect(await told()).toEqual([
      `Your table for “Ogród” is not saved. It is in the notebook “${name}”.`,
    ]);
    expect(await question()).not.toHaveTextContent('Could not save your text');
    await answer('Discard');
    await waitFor(() => expect(quits(shell.commands)).toEqual(['quit_hold', 'quit_request']));
    await shell.emit(QUIT_REQUESTED_EVENT);
    await waitFor(() => expect(quits(shell.commands).at(-1)).toBe('quit_app'));
  });

  it("has a browser's tab ask, until nothing is unsaved", async () => {
    await open();
    removeShell();
    cleanup();
    render(<App client={new BrulionClient(createMockTransport({ language: 'en' }))} />);
    await screen.findByTestId('journal-view');
    const closing = () => {
      const event = new Event('beforeunload', { cancelable: true });
      window.dispatchEvent(event);
      return event.defaultPrevented;
    };
    expect(closing()).toBe(false);
    draw('rysunek');
    expect(closing()).toBe(true);
    deleteDrawingDraft('rysunek');
    expect(closing()).toBe(false);
  });
});

describe('another notebook', () => {
  it('asks about the drafts that go with the keys, and keeps the others for their notebook', async () => {
    await open();
    const first = state().vaultPath;
    comment('Tajna.md', { body: 'tajne', touchedUnlockedSecret: true });
    comment('Ogród.md', { body: 'Grab?' });
    let opened: Promise<boolean> = Promise.resolve(false);
    act(() => void (opened = state().openVault(SECOND)));
    expect(await told()).toEqual(['Your comment on “Tajna” is not saved.']);
    await answer('Keep editing');
    await act(async () => expect(await opened).toBe(false));
    expect(state().vaultPath).toBe(first);
    expect(unsavedDrafts()).toHaveLength(2);

    act(() => void (opened = state().openVault(SECOND)));
    await answer('Discard');
    await act(async () => expect(await opened).toBe(true));
    expect(unsavedDrafts().map(({ pageId }) => pageId)).toEqual(['Ogród.md']);

    // Back there, nothing is asked and the draft is where it was.
    await act(async () => {
      await state().openVault(first);
    });
    expect(isAsked()).toBe(false);
    expect(unsavedDrafts()).toMatchObject([{ vaultPath: first, pageId: 'Ogród.md' }]);
  });

  it('asks nothing when the same one is opened again: it keeps its keys', async () => {
    await open();
    comment('Tajna.md', { body: 'tajne', touchedUnlockedSecret: true });
    await act(async () => {
      expect(await state().openVault(state().vaultPath)).toBe(true);
    });
    expect(unsavedDrafts()).toHaveLength(1);
  });
});
