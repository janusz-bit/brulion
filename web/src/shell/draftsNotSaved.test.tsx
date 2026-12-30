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
import { AttachmentsView } from '@/views/AttachmentsView';
import { PdfViewer } from '@/views/m10a/pdf/PdfViewer';
import { PdfTabView } from '@/views/PdfTabView';
import { CommentsPanel } from './CommentsPanel';
import { draftSave, flushActiveEdits } from './draftFlush';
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
  /** Calls that take their time, and may fail then. */
  const slow = new Map<string, () => Promise<void>>();
  const transport: RpcTransport = {
    ...base,
    call: (async (method: string, params: unknown) => {
      if (method === 'page.write' && !file.isWritable) {
        throw new RpcCallError('No space left on device', 'io_error');
      }
      await slow.get(method)?.();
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
  return { base, file, shell, slow };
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

const strokes = () =>
  screen.getByTestId('drawing-svg-canvas').querySelectorAll('[data-element-id]').length;

function drawStroke(canvas: HTMLElement) {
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
}

/** Opens the drawing board and draws a stroke on it. */
async function drawOnBoard(insertIntoPageId?: string) {
  act(() => state().openDrawingBoard({ insertIntoPageId }));
  drawStroke(await screen.findByTestId('drawing-svg-canvas'));
  expect(strokes()).toBe(1);
}

describe('the app asked to quit', () => {
  it('asks about a stroke on the board, and keeps the board as it is', async () => {
    const { shell } = await open();
    await drawOnBoard();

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

  it('asks about the sketch of the Canvas view, which another view has taken the place of', async () => {
    const { shell } = await open();
    await act(() => state().navigate({ destination: 'canvas' }));
    fireEvent.click(await screen.findByRole('tab', { name: 'Sketch / drawing' }));
    drawStroke(await screen.findByTestId('drawing-svg'));
    await act(() => state().navigate({ destination: 'journal' }));
    await waitFor(() => expect(screen.queryByTestId('drawing-svg')).toBeNull());

    await shell.emit(QUIT_REQUESTED_EVENT);
    expect(await told()).toEqual(['Your sketch in “Canvas” is not saved.']);
    await answer('Keep editing');
    await act(() => state().navigate({ destination: 'canvas' }));
    fireEvent.click(await screen.findByRole('tab', { name: 'Sketch / drawing' }));
    const sketch = await screen.findByTestId('drawing-svg');
    expect(sketch.querySelectorAll('[data-stroke-id]')).toHaveLength(1);

    // Cleared, it is nothing to ask about.
    fireEvent.click(screen.getByRole('button', { name: 'Clear' }));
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

describe('the app asked to quit while a save is on its way', () => {
  const PDF = 'docs/żółw.pdf';
  const type = (field: HTMLElement, value: string) => fireEvent.change(field, { target: { value } });
  const openComments = async () => {
    await act(() => state().openPage(PAGE));
    render(<CommentsPanel />);
    return within(await screen.findByTestId('comments-panel'));
  };
  const openPdf = () =>
    act(() =>
      useAppStore.setState({
        attachments: [
          {
            id: 'att-żółw',
            kind: 'pdf',
            name: 'żółw.pdf',
            path: PDF,
            pageCount: 1,
            referencedBy: [],
            sizeBytes: 1,
            updatedAt: '2026-12-22T10:00:00Z',
          },
        ],
        attachmentsHydrated: true,
        tabs: [
          { id: 'pdf', title: 'żółw.pdf', pinned: false, target: { destination: 'pdf', filePath: PDF } },
        ],
        activeTabId: 'pdf',
      }),
    );
  const pdfNote = 'Your note on “żółw.pdf” is not saved.';
  const aboutPage = 'Your comment on “Nocny 2 — założenia” is not saved.';

  /** What is saved, the call that does it, how it is written and sent, and what the question says. */
  const SAVES: Array<[string, string, () => Promise<void>, string]> = [
    [
      'a drawing',
      'drawing.save',
      async () => {
        await drawOnBoard();
        fireEvent.click(screen.getByTestId('drawing-save-btn'));
      },
      'Your new drawing is not saved.',
    ],
    [
      'a comment',
      'comments.add',
      async () => {
        const panel = await openComments();
        type(panel.getByTestId('comment-body-input'), 'Czy żółw?');
        fireEvent.submit(panel.getByTestId('comment-add-form'));
      },
      aboutPage,
    ],
    [
      'an answer to a comment',
      'comments.add',
      async () => {
        const panel = await openComments();
        fireEvent.click(panel.getByTestId('comment-reply-toggle-cmt-seed-1'));
        type(panel.getByTestId('comment-reply-input-cmt-seed-1'), 'Grab.');
        fireEvent.submit(panel.getByTestId('comment-reply-form-cmt-seed-1'));
      },
      aboutPage,
    ],
    [
      'a passage of a PDF for the journal',
      'editor.command',
      async () => {
        openPdf();
        render(<PdfTabView />);
        type(await screen.findByTestId('pdf-cite-input'), 'źdźbło');
        fireEvent.submit(screen.getByTestId('pdf-cite-bar'));
      },
      pdfNote,
    ],
    [
      'a card on a PDF',
      'pdf_add_visual_annotation',
      async () => {
        const card = { page: 1, anchor: { x: 0.1, y: 0.2 }, text: 'Źródło?', color: 'blue' as const };
        upsertPdfNoteCardDraft(state().vaultPath, PDF, { ...card, open: true });
        render(
          <PdfViewer
            filePath={PDF}
            fileName="żółw.pdf"
            pageCount={1}
            page={1}
            onPageChange={() => {}}
            zoom={100}
            onZoomChange={() => {}}
          />,
        );
        fireEvent.click(await screen.findByTestId('pdf-note-save-btn'));
      },
      pdfNote,
    ],
    [
      'a note in the form of a PDF',
      'pdf_add_annotation',
      async () => {
        openPdf();
        render(<AttachmentsView />);
        const file = within(await screen.findByTestId('attachment-card-att-żółw'));
        fireEvent.click(file.getByRole('button', { name: 'żółw.pdf' }));
        type(await screen.findByTestId('pdf-ann-text-input'), 'uwaga');
        fireEvent.submit(screen.getByTestId('pdf-add-annotation-form'));
      },
      pdfNote,
    ],
  ];

  /** `call` answers after a while, or fails then. */
  function slowDown({ shell, slow }: Awaited<ReturnType<typeof open>>, call: string, fails = false) {
    const wait = async () => {
      await new Promise((resolve) => setTimeout(resolve, 100));
      if (fails) throw new RpcCallError('No space left on device', 'io_error');
    };
    slow.set(call, wait);
    shell.answers.set(call, async () => {
      await wait();
      return { ok: true, annotationsCount: 1 };
    });
  }

  it.each(SAVES)('waits for that of %s, and asks nothing', async (_name, call, save) => {
    const app = await open();
    slowDown(app, call);
    await save();
    expect(unsavedDrafts()).toHaveLength(1);
    await app.shell.emit(QUIT_REQUESTED_EVENT);
    await waitFor(() => expect(quits(app.shell.commands)).toEqual(['quit_app']));
    expect(unsavedDrafts()).toEqual([]);
  });

  it.each(SAVES)('asks about %s whose save fails', async (_name, call, save, asked) => {
    const app = await open();
    slowDown(app, call, true);
    await save();
    await app.shell.emit(QUIT_REQUESTED_EVENT);
    expect(await told()).toEqual([asked]);
    expect(quits(app.shell.commands)).toEqual(['quit_hold']);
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
    const banner = await screen.findByTestId('page-window-away');
    await settle();
    expect(banner).toHaveTextContent(
      'Your unsaved work stays in this window. Open that notebook again to go on with it.',
    );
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

  it('asks again on its own close button about unsaved drafts after Discard to a waiting quit (open notebook)', async () => {
    const { shell } = await open('page');
    const held = (commands: string[]) =>
      commands.filter((command) => command === 'window_hold').length;
    draw('z pliku', { activeDrawingPath: 'assets/Żółw na łące.svg' });
    comment('Projekty/Gęślą jaźń.md', { body: 'Czy ąćęłńóśźż?' });
    setPdfCiteDraft(state().vaultPath, 'docs/żółw.pdf', 'cytat źródłowy');

    // Window A answers "Discard" to quit while Window B is still waiting.
    await shell.emit(QUIT_REQUESTED_EVENT);
    expect(await told()).toEqual([
      'Your drawing “Żółw na łące.svg” is not saved.',
      'Your comment on “Projekty/Gęślą jaźń” is not saved.',
      'Your note on “żółw.pdf” is not saved.',
    ]);
    await answer('Discard');
    await waitFor(() => expect(quits(shell.commands)).toEqual(['quit_hold', 'quit_request']));

    // The second quit round-trip does NOT ask Window A again.
    await shell.emit(QUIT_REQUESTED_EVENT);
    await waitFor(() =>
      expect(quits(shell.commands)).toEqual(['quit_hold', 'quit_request', 'quit_app']),
    );
    expect(isAsked()).toBe(false);
    // Drafts were only let go of for the quit, not for the window's own close button.
    expect(draftsToAskAbout()).toHaveLength(3);

    // Closing Window A by its own button MUST still ask about all three drafts.
    await shell.emit('tauri://close-requested');
    expect(await told()).toEqual([
      'Your drawing “Żółw na łące.svg” is not saved.',
      'Your comment on “Projekty/Gęślą jaźń” is not saved.',
      'Your note on “żółw.pdf” is not saved.',
    ]);
    expect(held(shell.commands)).toBe(1);
    await answer('Keep editing');
    await settle();
    expect(closed(shell.commands)).toBe(0);
    expect(unsavedDrafts()).toHaveLength(3);

    // The second quit round-trip still does not re-ask, and quit-called-off resets it cleanly.
    await shell.emit(QUIT_REQUESTED_EVENT);
    await waitFor(() =>
      expect(quits(shell.commands)).toEqual(['quit_hold', 'quit_request', 'quit_app', 'quit_app']),
    );
    await shell.emit(QUIT_CALLED_OFF_EVENT);
    await shell.emit(QUIT_REQUESTED_EVENT);
    expect(await told()).toHaveLength(3);
    await answer('Discard');
    await waitFor(() => expect(quits(shell.commands).at(-1)).toBe('quit_request'));

    // Answering "Discard" on the window's own close button closes cleanly without double-prompting.
    await shell.emit('tauri://close-requested');
    expect(await told()).toHaveLength(3);
    await answer('Discard');
    await waitFor(() => expect(closed(shell.commands)).toBe(1));
  });

  it('asks again on its own close button about an unsaved draft after Discard to a waiting quit (notebook away)', async () => {
    const { shell } = await open('page');
    const held = (commands: string[]) =>
      commands.filter((command) => command === 'window_hold').length;
    const { recentVaults, vaultPath } = state();
    const { name } = recentVaults.find(({ path }) => path === vaultPath)!;
    table('Projekty/Ogród ąćęłńóśźż.md');
    act(() => useAppStore.setState({ notebookIsAway: true }));
    await screen.findByTestId('page-window-away');

    await shell.emit(QUIT_REQUESTED_EVENT);
    const expectedLine = `Your table for “Ogród ąćęłńóśźż” is not saved. It is in the notebook “${name}”.`;
    expect(await told()).toEqual([expectedLine]);
    await answer('Discard');
    await waitFor(() => expect(quits(shell.commands)).toEqual(['quit_hold', 'quit_request']));
    await shell.emit(QUIT_REQUESTED_EVENT);
    await waitFor(() => expect(quits(shell.commands).at(-1)).toBe('quit_app'));
    expect(isAsked()).toBe(false);

    // Clicking Window A's own close button while Window B waits MUST still ask!
    await shell.emit('tauri://close-requested');
    expect(await told()).toEqual([expectedLine]);
    expect(held(shell.commands)).toBe(1);
    await answer('Keep editing');
    await settle();
    expect(closed(shell.commands)).toBe(0);
    expect(unsavedDrafts()).toHaveLength(1);

    await shell.emit('tauri://close-requested');
    expect(await told()).toEqual([expectedLine]);
    await answer('Discard');
    await waitFor(() => expect(closed(shell.commands)).toBe(1));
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

describe('a note that is deleted', () => {
  const kept = () => unsavedDrafts().map(({ kind, pageId }) => [kind, pageId]);
  const writeAbout = (pageId: string) => {
    comment(pageId, { body: 'Czy żółw?' });
    comment(pageId, { body: 'Tajne', touchedUnlockedSecret: true });
    hideSecretSessionDrafts({ vaultPath: state().vaultPath, pageId });
    comment(pageId, { body: 'Czy żółw?' });
    table(pageId);
    draw(`do ${pageId}`, { insertTargetPageId: pageId });
  };

  it('takes its comment and its table along, and leaves the drawing as a new one', async () => {
    const { shell } = await open();
    writeAbout(PAGE);
    comment('Ogród.md', { body: 'Grab?' });
    comment(PAGE, { body: 'Grab?' }, '/inny');
    await act(() => state().deletePage(PAGE));
    expect(kept()).toEqual([
      ['drawing', null],
      ['comment', 'Ogród.md'],
      ['comment', PAGE],
    ]);
    expect(unsavedDrafts()[2]!.vaultPath).toBe('/inny');
    await shell.emit(QUIT_REQUESTED_EVENT);
    expect((await told())[0]).toBe('Your new drawing is not saved.');
  });

  it('goes the same way with others; what is about one that stays is kept', async () => {
    const { base } = await open();
    const { pages } = await base.call('pages.listMeta', {});
    const second = pages.find(({ id }) => id !== PAGE)!.id;
    writeAbout(PAGE);
    comment(second, { body: 'Czy grab?' });
    // (No note of the notebook: it is not deleted.)
    comment('Ogród.md', { body: 'Grab?' });
    const pageIds = ['Ogród.md', second, PAGE];
    await act(async () => {
      await state().runPagesBulkAction({ action: 'favorite', pageIds });
    });
    expect(kept()).toHaveLength(6);
    await act(async () => {
      await state().runPagesBulkAction({ action: 'delete', pageIds });
    });
    expect(kept()).toEqual([
      ['drawing', null],
      ['comment', 'Ogród.md'],
    ]);
  });

  it('keeps everything when it could not be deleted', async () => {
    const { slow } = await open();
    writeAbout(PAGE);
    const before = kept();
    expect(before).toHaveLength(4);
    slow.set('page.delete', async () => {
      expect(kept()).toEqual(before);
      throw new RpcCallError('No space left on device', 'io_error');
    });
    await act(async () => {
      await expect(state().deletePage(PAGE)).rejects.toThrow('No space left on device');
    });
    expect(kept()).toEqual(before);
  });

  it('is no target of the board that is open for it any more', async () => {
    await open();
    await drawOnBoard(PAGE);
    expect(kept()).toEqual([['drawing', PAGE]]);
    await act(() => state().deletePage(PAGE));
    expect(kept()).toEqual([['drawing', null]]);
    expect(strokes()).toBe(1);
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

  it('waits for the save of a draft that would go with the keys, and asks nothing', async () => {
    await open();
    const first = state().vaultPath;
    comment('Tajna.md', { body: 'tajne', touchedUnlockedSecret: true });
    const saved = new Promise((resolve) => setTimeout(resolve, 100));
    draftSave(saved.then(() => clearPageCommentDraft(first, 'Tajna.md')));
    await act(async () => expect(await state().openVault(SECOND)).toBe(true));
    expect(isAsked()).toBe(false);
  });

  it.each(['', '/'])('asks nothing when the same one is opened again (…%s): it keeps its keys', async (end) => {
    await open();
    comment('Tajna.md', { body: 'tajne', touchedUnlockedSecret: true });
    act(() => void state().openVault(`${state().vaultPath}${end}`));
    await settle();
    expect(isAsked()).toBe(false);
  });

  it.each([
    ['of the app', () => state().lockVault()],
    ['of the encrypted notes', () => state().lockEncryptedNote()],
  ])('stays closed when a lock %s takes what is asked about: only an answer leaves', async (_name, lock) => {
    const { base } = await open();
    const call = vi.spyOn(base, 'call');
    const first = state().vaultPath;
    comment('Tajna.md', { body: 'tajne', touchedUnlockedSecret: true });
    let opened: Promise<boolean> = Promise.resolve(true);
    act(() => void (opened = state().openVault(SECOND)));
    await question();
    await act(lock);
    await waitFor(() => expect(unsavedDrafts()).toEqual([]));
    await act(async () => expect(await opened).toBe(false));
    expect(state().vaultPath).toBe(first);
    expect(call.mock.calls.map(([method]) => method)).not.toContain('vault.open');
    expect(isAsked()).toBe(false);
  });
});
