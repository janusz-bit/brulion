import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AttachmentItem, DrawingElementDto, DrawingSceneDto, PageDetail } from '@/rpc';
import { BrulionClient, createMockTransport, loadBrowserParity } from '@/rpc';
import { handleAndroidBack } from '@/shell/androidBack';
import { CommentsPanel } from '@/shell/CommentsPanel';
import { DrawingBoardModal } from '@/shell/DrawingBoardModal';
import { FolderActionModal } from '@/shell/FolderActionModal';
import { resetOverlayStackForTests } from '@/shell/overlayStack';
import { clearAllSessionDrafts } from '@/shell/sessionDrafts';
import { ShellAiReportDialog } from '@/shell/ShellAiReportDialog';
import { useAppStore } from '@/store/appStore';
import { AttachmentsView } from '@/views/AttachmentsView';
import { CalendarAddDialog, type CalendarAddInitial } from '@/views/CalendarAddDialog';
import { PdfViewer } from '@/views/m10a/pdf/PdfViewer';
import { PdfTabView } from '@/views/PdfTabView';

function drawStrokeOnCanvas() {
  fireEvent.click(screen.getByTestId('drawing-tool-freedraw'));
  const canvas = screen.getByTestId('drawing-svg-canvas');
  const makePtr = (type: string, x: number, y: number) => {
    const e = new MouseEvent(type, { bubbles: true, clientX: x, clientY: y });
    Object.defineProperty(e, 'pointerType', { value: 'mouse' });
    Object.defineProperty(e, 'pressure', { value: 0.5 });
    return e;
  };
  fireEvent(canvas, makePtr('pointerdown', 30, 30));
  fireEvent(canvas, makePtr('pointermove', 80, 60));
  fireEvent(canvas, makePtr('pointermove', 130, 95));
  fireEvent(canvas, makePtr('pointerup', 130, 95));
}

function drawingElementCount(): number {
  return screen.getByTestId('drawing-svg-canvas').querySelectorAll('[data-element-id]').length;
}

function clickModalScrim() {
  const backdrops = document.body.querySelectorAll<HTMLElement>('.b-modal-backdrop');
  const topBackdrop = backdrops[backdrops.length - 1];
  expect(topBackdrop).toBeTruthy();
  fireEvent.mouseDown(topBackdrop!);
}

function makeRect(id: string): DrawingElementDto {
  return {
    id,
    kind: 'rect',
    x: 16,
    y: 20,
    width: 64,
    height: 40,
    strokeColor: '#ff7a66',
    strokeWidth: 2,
    opacity: 1,
    points: [],
  } as unknown as DrawingElementDto;
}

function makeScene(
  path: string,
  elements: DrawingElementDto[],
  extra: Partial<DrawingSceneDto> = {},
): DrawingSceneDto {
  return {
    path,
    width: 800,
    height: 480,
    darkBacking: false,
    elements,
    ...extra,
  };
}

function makePage(id: string, title: string, blockText: string, blockId?: string): PageDetail {
  return {
    id,
    title,
    path: id,
    folder: '',
    content: `- ${blockText}${blockId ? ` ^${blockId}` : ''}\n`,
    tags: [],
    properties: [],
    blocks: [
      {
        id: `eb-${id}-1`,
        text: blockText,
        indent: 0,
        line: 0,
        kind: 'bullet',
        checked: null,
        collapsed: false,
        ...(blockId ? { blockId } : {}),
      } as unknown as PageDetail['blocks'][number],
    ],
    updatedAt: '2026-12-22T10:00:00Z',
  } as unknown as PageDetail;
}

describe('Unsaved work protection — dialogs and view drafts', () => {
  beforeEach(() => {
    localStorage.clear();
    clearAllSessionDrafts();
    resetOverlayStackForTests();
  });

  afterEach(() => {
    cleanup();
    useAppStore.getState().dispose();
    clearAllSessionDrafts();
    resetOverlayStackForTests();
    delete (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
    vi.restoreAllMocks();
  });

  it('DrawingBoardModal asks before discarding dirty work across Esc, scrim, button, and Android Back, focuses Keep editing, and closes clean boards at once', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });

    const { unmount } = render(<DrawingBoardModal />);

    // Clean board (including opened for a note): closes at once on Esc, scrim, button, Back.
    for (const how of ['esc', 'scrim', 'button', 'back'] as const) {
      act(() => {
        useAppStore.getState().openDrawingBoard({ insertIntoPageId: 'Notatka.md' });
      });
      expect(screen.getByTestId('drawing-board-modal')).toBeInTheDocument();
      expect(screen.queryByTestId('drawing-unsaved-badge')).toBeNull();
      if (how === 'esc') {
        fireEvent.keyDown(window, { key: 'Escape' });
      } else if (how === 'scrim') {
        clickModalScrim();
      } else if (how === 'button') {
        fireEvent.click(screen.getByTestId('drawing-close-btn'));
      } else {
        act(() => {
          expect(handleAndroidBack()).toBe(true);
        });
      }
      expect(useAppStore.getState().drawingBoardOpen).toBe(false);
      expect(screen.queryByTestId('drawing-discard-confirm')).toBeNull();
    }

    // Dirty board: Esc, scrim, Close button, and Android Back all ask first.
    act(() => {
      useAppStore.getState().openDrawingBoard({ insertIntoPageId: 'Notatka.md' });
    });
    drawStrokeOnCanvas();
    expect(drawingElementCount()).toBe(1);
    expect(screen.getByTestId('drawing-unsaved-badge')).toBeInTheDocument();

    for (const how of ['esc', 'scrim', 'button', 'back'] as const) {
      if (how === 'esc') {
        fireEvent.keyDown(window, { key: 'Escape' });
      } else if (how === 'scrim') {
        clickModalScrim();
      } else if (how === 'button') {
        fireEvent.click(screen.getByTestId('drawing-close-btn'));
      } else {
        act(() => {
          expect(handleAndroidBack()).toBe(true);
        });
      }

      expect(useAppStore.getState().drawingBoardOpen).toBe(true);
      const ask = screen.getByTestId('drawing-discard-confirm');
      const keepBtn = screen.getByTestId('drawing-discard-keep');
      expect(ask).toBeInTheDocument();
      expect(keepBtn).toHaveFocus();

      // A second close trigger never stacks a second question or closes the board.
      expect(screen.getAllByTestId('drawing-discard-confirm')).toHaveLength(1);

      if (how === 'esc' || how === 'back') {
        // Esc / Back while the question is open returns to the work and keeps the dialog open.
        if (how === 'esc') {
          fireEvent.keyDown(keepBtn, { key: 'Escape' });
        } else {
          act(() => {
            expect(handleAndroidBack()).toBe(true);
          });
        }
      } else {
        fireEvent.click(keepBtn);
      }

      expect(screen.queryByTestId('drawing-discard-confirm')).toBeNull();
      expect(useAppStore.getState().drawingBoardOpen).toBe(true);
      expect(drawingElementCount()).toBe(1);
    }

    // Confirming "Discard" closes the board and throws the unsaved stroke away.
    fireEvent.keyDown(window, { key: 'Escape' });
    fireEvent.click(screen.getByTestId('drawing-discard-btn'));
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);

    // Reopening starts blank.
    act(() => {
      useAppStore.getState().openDrawingBoard();
    });
    expect(drawingElementCount()).toBe(0);
    expect(screen.queryByTestId('drawing-unsaved-badge')).toBeNull();
    fireEvent.click(screen.getByTestId('drawing-close-btn'));
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);
    unmount();
  });

  it('CalendarAddDialog asks before discarding a new calendar event across Esc, scrim, close/cancel buttons, and Android Back, and closes clean dialogs at once', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });

    let openInitial: CalendarAddInitial | null = {
      date: '2026-12-22',
      startTime: '10:00',
      allDay: false,
    };
    const handleClose = vi.fn(() => {
      openInitial = null;
    });
    const { rerender, unmount } = render(
      <CalendarAddDialog initial={openInitial} onClose={handleClose} />,
    );

    // Clean: closes at once.
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(handleClose).toHaveBeenCalledTimes(1);

    openInitial = { date: '2026-12-22', startTime: '10:00', allDay: false };
    handleClose.mockClear();
    rerender(<CalendarAddDialog initial={openInitial} onClose={handleClose} />);

    const titleInput = screen.getByTestId('calendar-add-title-input');
    fireEvent.change(titleInput, { target: { value: 'Spotkanie o żółwiach i źdźbłach' } });

    for (const how of ['esc', 'scrim', 'close', 'cancel', 'back'] as const) {
      if (how === 'esc') {
        fireEvent.keyDown(window, { key: 'Escape' });
      } else if (how === 'scrim') {
        clickModalScrim();
      } else if (how === 'close') {
        fireEvent.click(screen.getByTestId('calendar-add-close-btn'));
      } else if (how === 'cancel') {
        fireEvent.click(screen.getByTestId('calendar-add-cancel-btn'));
      } else {
        act(() => {
          expect(handleAndroidBack()).toBe(true);
        });
      }

      expect(handleClose).not.toHaveBeenCalled();
      const keepBtn = screen.getByTestId('calendar-add-discard-keep');
      expect(screen.getByTestId('calendar-add-discard-confirm')).toBeInTheDocument();
      expect(keepBtn).toHaveFocus();

      // Repeated close button click does not stack a second question or discard.
      fireEvent.click(screen.getByTestId('calendar-add-close-btn'));
      expect(screen.getAllByTestId('calendar-add-discard-confirm')).toHaveLength(1);
      expect(handleClose).not.toHaveBeenCalled();

      if (how === 'esc') {
        fireEvent.keyDown(keepBtn, { key: 'Escape' });
      } else {
        fireEvent.click(keepBtn);
      }
      expect(screen.queryByTestId('calendar-add-discard-confirm')).toBeNull();
      expect(screen.getByTestId('calendar-add-title-input')).toHaveValue(
        'Spotkanie o żółwiach i źdźbłach',
      );
    }

    // Discard closes and reopening starts clean.
    fireEvent.click(screen.getByTestId('calendar-add-cancel-btn'));
    fireEvent.click(screen.getByTestId('calendar-add-discard-btn'));
    expect(handleClose).toHaveBeenCalledTimes(1);
    rerender(<CalendarAddDialog initial={null} onClose={handleClose} />);
    rerender(
      <CalendarAddDialog
        initial={{ date: '2026-12-23', startTime: '11:00', allDay: false }}
        onClose={handleClose}
      />,
    );
    expect(screen.getByTestId('calendar-add-title-input')).toHaveValue('');
    unmount();
  });

  it('ShellAiReportDialog asks before discarding a dirty report across Esc, scrim, close button, and Android Back, and closes clean dialogs at once', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });

    const { unmount } = render(<ShellAiReportDialog />);

    // Clean: closes at once.
    act(() => {
      useAppStore.getState().openAiReportDialog({
        responseText: 'Odpowiedź modelu',
        promptText: 'Pytanie o łódź',
        modelName: 'TestModel',
        placeCode: 'chat',
      });
    });
    expect(screen.getByTestId('ai-report-dialog')).toBeInTheDocument();
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(useAppStore.getState().aiReportTarget).toBeNull();

    // Dirty comment: asks on Esc, scrim, close button, and Android Back.
    act(() => {
      useAppStore.getState().openAiReportDialog({
        responseText: 'Odpowiedź modelu',
        promptText: 'Pytanie o łódź',
        modelName: 'TestModel',
        placeCode: 'chat',
      });
    });
    fireEvent.change(screen.getByTestId('ai-report-comment'), {
      target: { value: 'Zmyślony cytat z żółwiem ąćęłńóśźż' },
    });

    for (const how of ['esc', 'scrim', 'button', 'back'] as const) {
      if (how === 'esc') {
        fireEvent.keyDown(window, { key: 'Escape' });
      } else if (how === 'scrim') {
        clickModalScrim();
      } else if (how === 'button') {
        fireEvent.click(screen.getByTestId('ai-report-close'));
      } else {
        act(() => {
          expect(handleAndroidBack()).toBe(true);
        });
      }

      expect(useAppStore.getState().aiReportTarget).not.toBeNull();
      const keepBtn = screen.getByTestId('ai-report-discard-keep');
      expect(screen.getByTestId('ai-report-discard-confirm')).toBeInTheDocument();
      expect(keepBtn).toHaveFocus();

      fireEvent.click(screen.getByTestId('ai-report-close'));
      expect(screen.getAllByTestId('ai-report-discard-confirm')).toHaveLength(1);

      if (how === 'esc') {
        fireEvent.keyDown(keepBtn, { key: 'Escape' });
      } else {
        fireEvent.click(keepBtn);
      }
      expect(screen.queryByTestId('ai-report-discard-confirm')).toBeNull();
      expect(screen.getByTestId('ai-report-comment')).toHaveValue(
        'Zmyślony cytat z żółwiem ąćęłńóśźż',
      );
    }

    // Discard closes; reopening starts empty.
    fireEvent.keyDown(window, { key: 'Escape' });
    fireEvent.click(screen.getByTestId('ai-report-discard-btn'));
    expect(useAppStore.getState().aiReportTarget).toBeNull();

    act(() => {
      useAppStore.getState().openAiReportDialog({
        responseText: 'Inna odpowiedź',
        placeCode: 'chat',
      });
    });
    expect(screen.getByTestId('ai-report-comment')).toHaveValue('');
    fireEvent.click(screen.getByTestId('ai-report-close'));
    expect(useAppStore.getState().aiReportTarget).toBeNull();
    unmount();
  });

  it('FolderActionModal (one-line name form) closes without a question even after typing', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });

    const { unmount } = render(<FolderActionModal />);
    act(() => {
      useAppStore.getState().setFolderModal({ mode: 'create-folder' });
    });
    const input = screen.getByRole('textbox');
    fireEvent.change(input, { target: { value: 'Katalog źdźbła' } });
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(useAppStore.getState().folderModal).toBeNull();
    unmount();
  });

  it('tracks DrawingBoardModal dirty state across undo to start, save, existing drawings, and involuntary store closes', async () => {
    const savedScenes = new Map<string, DrawingSceneDto>([
      ['assets/istniejący-żółw.svg', makeScene('assets/istniejący-żółw.svg', [makeRect('r1')])],
    ]);
    const saveDrawing = vi.fn(async (params: { path: string; elements: DrawingElementDto[]; darkBacking: boolean }) => {
      savedScenes.set(params.path, makeScene(params.path, params.elements, { darkBacking: params.darkBacking }));
      return { path: params.path };
    });
    const readDrawing = vi.fn(async (path: string) => savedScenes.get(path) ?? null);
    const client = new BrulionClient(createMockTransport({ language: 'pl' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });
    useAppStore.setState({
      vaultPath: '/vault-a',
      readDrawing: readDrawing as never,
      saveDrawing: saveDrawing as never,
    });

    // 1. Undo back to the start makes the board clean; Redo makes it dirty; Save makes it clean; Undo after Save makes it dirty.
    let view = render(<DrawingBoardModal />);
    act(() => {
      useAppStore.getState().openDrawingBoard({ insertIntoPageId: 'Notatka.md' });
    });
    expect(screen.queryByTestId('drawing-unsaved-badge')).toBeNull();

    drawStrokeOnCanvas();
    expect(drawingElementCount()).toBe(1);
    expect(screen.getByTestId('drawing-unsaved-badge')).toBeInTheDocument();

    fireEvent.click(screen.getByTestId('drawing-undo-btn'));
    expect(drawingElementCount()).toBe(0);
    expect(screen.queryByTestId('drawing-unsaved-badge')).toBeNull();
    // Clean after undo -> Esc closes at once with no question.
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);

    // Reopen, draw, save -> clean; undo after save -> dirty again.
    act(() => {
      useAppStore.getState().openDrawingBoard({ insertIntoPageId: 'Notatka.md' });
    });
    drawStrokeOnCanvas();
    expect(screen.getByTestId('drawing-unsaved-badge')).toBeInTheDocument();
    await act(async () => {
      fireEvent.click(screen.getByTestId('drawing-save-btn'));
    });
    expect(saveDrawing).toHaveBeenCalledTimes(1);
    expect(screen.queryByTestId('drawing-unsaved-badge')).toBeNull();

    fireEvent.click(screen.getByTestId('drawing-undo-btn'));
    expect(screen.getByTestId('drawing-unsaved-badge')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('drawing-redo-btn'));
    expect(screen.queryByTestId('drawing-unsaved-badge')).toBeNull();
    fireEvent.click(screen.getByTestId('drawing-close-btn'));
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);

    // 2. Opening an existing drawing starts clean.
    act(() => {
      useAppStore.getState().openDrawingBoard({ path: 'assets/istniejący-żółw.svg' });
    });
    await waitFor(() => expect(drawingElementCount()).toBe(1));
    expect(screen.queryByTestId('drawing-unsaved-badge')).toBeNull();

    // 3. Involuntary closes by the store (another overlay, CLI navigate, notebook switch, App Lock) keep the unsaved strokes.
    drawStrokeOnCanvas();
    expect(drawingElementCount()).toBe(2);
    expect(screen.getByTestId('drawing-unsaved-badge')).toBeInTheDocument();

    // Simulate AppShell's renderLazyModal unmounting DrawingBoardModal when setPaletteOpen(true) closes it.
    act(() => {
      useAppStore.getState().setPaletteOpen(true);
    });
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);
    view.unmount();

    // Reopening DrawingBoardModal (even without passing path) restores the interrupted drawing & undo history.
    act(() => {
      useAppStore.getState().openDrawingBoard();
    });
    view = render(<DrawingBoardModal />);
    expect(useAppStore.getState().activeDrawingPath).toBe('assets/istniejący-żółw.svg');
    expect(drawingElementCount()).toBe(2);
    expect(screen.getByTestId('drawing-unsaved-badge')).toBeInTheDocument();
    expect(screen.getByTestId('drawing-draft-restored')).toBeInTheDocument();

    // CLI / deep-link navigate closes without hanging and preserves the draft.
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'tasks' });
    });
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);
    view.unmount();

    // Another vault does NOT see `/vault-a`'s draft.
    useAppStore.setState({ vaultPath: '/vault-b' });
    act(() => {
      useAppStore.getState().openDrawingBoard();
    });
    view = render(<DrawingBoardModal />);
    expect(drawingElementCount()).toBe(0);
    expect(screen.queryByTestId('drawing-unsaved-badge')).toBeNull();
    act(() => {
      useAppStore.getState().closeDrawingBoard();
    });
    view.unmount();

    // Returning to `/vault-a` still has `/vault-a`'s draft, and App Lock suspends & restores it on unlock.
    useAppStore.setState({ vaultPath: '/vault-a' });
    act(() => {
      useAppStore.getState().openDrawingBoard();
    });
    view = render(<DrawingBoardModal />);
    expect(drawingElementCount()).toBe(2);

    await act(async () => {
      await useAppStore.getState().runCommand('lock-vault');
    });
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);
    view.unmount();

    // Mock unlock succeeds (mock passphrase is empty or demo).
    vi.spyOn(client, 'call').mockImplementation((async (method: string) => {
      if (method === 'lock.unlock') {
        return { unlocked: true, retryAfterMs: 0, failedAttempts: 0 };
      }
      if (method === 'lock.status') {
        return {
          enabled: true,
          locked: false,
          pinConfigured: true,
          encryptedVault: false,
          failedAttempts: 0,
          retryAfterMs: 0,
          keyringCount: 0,
        };
      }
      return {};
    }) as typeof client.call);

    await act(async () => {
      await useAppStore.getState().unlockVault('1234');
    });
    expect(useAppStore.getState().drawingBoardOpen).toBe(true);
    view = render(<DrawingBoardModal />);
    expect(drawingElementCount()).toBe(2);
    expect(screen.getByTestId('drawing-unsaved-badge')).toBeInTheDocument();
    view.unmount();
  });

  it('CommentsPanel preserves inspector comment drafts per note while running and clears them after sending', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'pl' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });

    const pageA = makePage('Notatka-A.md', 'Notatka A', 'Akapit o żółwiu', 'blk-a1');
    const pageB = makePage('Notatka-B.md', 'Notatka B', 'Akapit o gęślach', 'blk-b1');
    const addPageComment = vi.fn(async () => {});

    useAppStore.setState({
      vaultPath: '/vault-pl',
      activeDestination: 'page',
      activePageId: pageA.id,
      activePage: pageA,
      activePageComments: { pageId: pageA.id, threads: [], openCount: 0 },
      addPageComment: addPageComment as never,
      pendingCommentQuote: 'żółwiu',
      pendingCommentBlock: {
        pageId: pageA.id,
        editorBlockId: 'eb-Notatka-A.md-1',
        blockId: 'blk-a1',
      },
    });

    let commentsView = render(<CommentsPanel />);
    expect(screen.getByTestId('comment-target-block-label')).toHaveTextContent('Akapit o żółwiu');
    fireEvent.change(screen.getByTestId('comment-body-input'), {
      target: { value: 'Sprawdzić przypis o żółwiu i źdźble ąćęłńóśźż' },
    });

    // Closing the inspector (unmounting CommentsPanel, e.g. Esc on mobile sheet or Ctrl+\) keeps the draft.
    commentsView.unmount();

    commentsView = render(<CommentsPanel />);
    expect(screen.getByTestId('comment-body-input')).toHaveValue(
      'Sprawdzić przypis o żółwiu i źdźble ąćęłńóśźż',
    );
    expect(screen.getByTestId('comment-quote-input')).toHaveValue('żółwiu');
    expect(screen.getByTestId('comment-target-block-label')).toHaveTextContent('Akapit o żółwiu');
    expect(screen.getByTestId('comment-draft-restored')).toBeInTheDocument();

    // Switching to another note shows an empty composer without Note A's draft.
    act(() => {
      useAppStore.setState({
        activePageId: pageB.id,
        activePage: pageB,
        activePageComments: { pageId: pageB.id, threads: [], openCount: 0 },
      });
    });
    expect(screen.getByTestId('comment-body-input')).toHaveValue('');
    expect(screen.queryByTestId('comment-draft-restored')).toBeNull();

    // Returning to Note A restores Note A's Polish draft and target block.
    act(() => {
      useAppStore.setState({
        activePageId: pageA.id,
        activePage: pageA,
        activePageComments: { pageId: pageA.id, threads: [], openCount: 0 },
      });
    });
    expect(screen.getByTestId('comment-body-input')).toHaveValue(
      'Sprawdzić przypis o żółwiu i źdźble ąćęłńóśźż',
    );
    expect(screen.getByTestId('comment-target-block-label')).toHaveTextContent('Akapit o żółwiu');

    // Sending clears the draft; reopening is empty.
    await act(async () => {
      fireEvent.click(screen.getByTestId('comment-submit-btn'));
    });
    expect(addPageComment).toHaveBeenCalledWith({
      pageId: 'Notatka-A.md',
      body: 'Sprawdzić przypis o żółwiu i źdźble ąćęłńóśźż',
      quote: 'żółwiu',
      blockId: 'blk-a1',
    });
    expect(screen.getByTestId('comment-body-input')).toHaveValue('');
    expect(screen.queryByTestId('comment-draft-restored')).toBeNull();
    commentsView.unmount();

    commentsView = render(<CommentsPanel />);
    expect(screen.getByTestId('comment-body-input')).toHaveValue('');
    commentsView.unmount();
  });

  it('PdfViewer, PdfTabView, and AttachmentsView preserve PDF note drafts per PDF while running and clear them after saving', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'pl' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });
    useAppStore.setState({ vaultPath: '/vault-pl' });
    let pdfView = render(
      <PdfViewer
        filePath="docs/żółw.pdf"
        fileName="żółw.pdf"
        pageCount={3}
        page={1}
        onPageChange={() => {}}
        zoom={100}
        onZoomChange={() => {}}
      />,
    );
    fireEvent.click(screen.getByTestId('pdf-tool-note'));
    fireEvent.mouseUp(screen.getByTestId('pdf-page-1'), { clientX: 120, clientY: 140 });
    fireEvent.change(screen.getByTestId('pdf-note-text'), {
      target: { value: 'Notatka na marginesie źdźbła ąćęłńóśźż' },
    });

    // Leave the PDF view (unmount) and open another PDF: other PDF does not show it.
    pdfView.unmount();
    pdfView = render(
      <PdfViewer
        filePath="docs/inny.pdf"
        fileName="inny.pdf"
        pageCount={2}
        page={1}
        onPageChange={() => {}}
        zoom={100}
        onZoomChange={() => {}}
      />,
    );
    expect(screen.queryByTestId('pdf-note-card')).toBeNull();
    pdfView.unmount();

    // Return to `docs/żółw.pdf`: the sticky note card and Polish text are restored!
    pdfView = render(
      <PdfViewer
        filePath="docs/żółw.pdf"
        fileName="żółw.pdf"
        pageCount={3}
        page={1}
        onPageChange={() => {}}
        zoom={100}
        onZoomChange={() => {}}
      />,
    );
    expect(screen.getByTestId('pdf-note-card')).toBeInTheDocument();
    expect(screen.getByTestId('pdf-note-text')).toHaveValue(
      'Notatka na marginesie źdźbła ąćęłńóśźż',
    );
    expect(screen.getByTestId('pdf-note-draft-restored')).toBeInTheDocument();

    // Saving the PDF note clears the draft; remounting starts clean.
    await act(async () => {
      fireEvent.click(screen.getByTestId('pdf-note-save-btn'));
    });
    expect(screen.queryByTestId('pdf-note-card')).toBeNull();
    pdfView.unmount();

    pdfView = render(
      <PdfViewer
        filePath="docs/żółw.pdf"
        fileName="żółw.pdf"
        pageCount={3}
        page={1}
        onPageChange={() => {}}
        zoom={100}
        onZoomChange={() => {}}
      />,
    );
    expect(screen.queryByTestId('pdf-note-card')).toBeNull();
    pdfView.unmount();

    // ---- 3. PDF cite/note bar in PdfTabView & PDF annotation note in AttachmentsView ----
    await loadBrowserParity();
    const pdfItems: AttachmentItem[] = [
      {
        id: 'att-1',
        kind: 'pdf',
        name: 'raport-łódź.pdf',
        path: 'docs/raport-łódź.pdf',
        pageCount: 4,
        referencedBy: [],
        sizeBytes: 2048,
        updatedAt: '2026-12-22T10:00:00Z',
      },
      {
        id: 'att-2',
        kind: 'pdf',
        name: 'drugi.pdf',
        path: 'docs/drugi.pdf',
        pageCount: 2,
        referencedBy: [],
        sizeBytes: 1024,
        updatedAt: '2026-12-22T10:00:00Z',
      },
    ];
    const origCall = client.call.bind(client);
    vi.spyOn(client, 'call').mockImplementation((async (method: string, params: unknown) => {
      if (method === 'attachments.list') {
        return { items: pdfItems, totalBytes: 3072 };
      }
      return (origCall as (m: string, p: unknown) => Promise<unknown>)(method, params);
    }) as typeof client.call);
    useAppStore.setState({
      attachments: pdfItems,
      attachmentsHydrated: true,
      tabs: [
        {
          id: 'tab-pdf',
          title: 'raport-łódź.pdf',
          pinned: false,
          target: { destination: 'pdf', filePath: 'docs/raport-łódź.pdf' },
        },
      ],
      activeTabId: 'tab-pdf',
    });

    let tabView = render(<PdfTabView />);
    const citeInput = await screen.findByTestId('pdf-cite-input');
    fireEvent.change(citeInput, { target: { value: 'Wniosek o żółwiach błotnych' } });
    tabView.unmount();

    // Another PDF does not show it.
    useAppStore.setState({
      tabs: [
        {
          id: 'tab-pdf',
          title: 'drugi.pdf',
          pinned: false,
          target: { destination: 'pdf', filePath: 'docs/drugi.pdf' },
        },
      ],
    });
    tabView = render(<PdfTabView />);
    expect(await screen.findByTestId('pdf-cite-input')).toHaveValue('');
    tabView.unmount();

    // Returning to `docs/raport-łódź.pdf` restores it, and submitting clears it.
    useAppStore.setState({
      tabs: [
        {
          id: 'tab-pdf',
          title: 'raport-łódź.pdf',
          pinned: false,
          target: { destination: 'pdf', filePath: 'docs/raport-łódź.pdf' },
        },
      ],
    });
    tabView = render(<PdfTabView />);
    expect(await screen.findByTestId('pdf-cite-input')).toHaveValue('Wniosek o żółwiach błotnych');
    await act(async () => {
      fireEvent.click(screen.getByTestId('pdf-cite-to-journal-btn'));
    });
    await waitFor(() => expect(screen.getByTestId('pdf-cite-input')).toHaveValue(''));
    tabView.unmount();

    // AttachmentsView PDF annotation form draft per PDF (native Tauri drawer):
    let cbId = 1;
    (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__ = {
      invoke: vi.fn(async (cmd: string) => {
        if (cmd === 'plugin:event|listen') return cbId++;
        if (cmd === 'pdf_inspect') return { pageCount: 4, outline: [], annotations: [] };
        if (cmd === 'pdf_render_page') {
          return { totalPages: 4, width: 600, height: 800, plainText: '', textSpans: [], outline: [], annotations: [] };
        }
        if (cmd === 'pdf_add_annotation') return { ok: true, annotationsCount: 1 };
        return undefined;
      }),
      convertFileSrc: vi.fn((p: string) => `asset://localhost/${encodeURIComponent(p)}`),
      transformCallback: vi.fn(() => cbId++),
      unregisterCallback: vi.fn(),
    };

    let attView = render(<AttachmentsView />);
    const card1 = await screen.findByTestId('attachment-card-att-1');
    fireEvent.click(within(card1).getByRole('button', { name: 'raport-łódź.pdf' }));
    const annInput = await screen.findByTestId('pdf-ann-text-input');
    fireEvent.change(annInput, { target: { value: 'Adnotacja do sekcji źdźbła' } });
    attView.unmount();

    attView = render(<AttachmentsView />);
    const card2 = await screen.findByTestId('attachment-card-att-2');
    fireEvent.click(within(card2).getByRole('button', { name: 'drugi.pdf' }));
    expect(await screen.findByTestId('pdf-ann-text-input')).toHaveValue('');
    const card1Again = screen.getByTestId('attachment-card-att-1');
    fireEvent.click(within(card1Again).getByRole('button', { name: 'raport-łódź.pdf' }));
    expect(await screen.findByTestId('pdf-ann-text-input')).toHaveValue(
      'Adnotacja do sekcji źdźbła',
    );
    expect(screen.getByTestId('pdf-ann-draft-restored')).toBeInTheDocument();

    await act(async () => {
      fireEvent.click(screen.getByTestId('pdf-ann-submit-btn'));
    });
    await waitFor(() => expect(screen.getByTestId('pdf-ann-text-input')).toHaveValue(''));
    attView.unmount();
  });
});
