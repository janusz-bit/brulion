import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AttachmentItem, DrawingElementDto, DrawingPointDto, DrawingSceneDto, PageDetail } from '@/rpc';
import { BrulionClient, createMockTransport, loadBrowserParity } from '@/rpc';
import { handleAndroidBack } from '@/shell/androidBack';
import { CommentsPanel } from '@/shell/CommentsPanel';
import { DrawingBoardModal } from '@/shell/DrawingBoardModal';
import { FolderActionModal } from '@/shell/FolderActionModal';
import { resetOverlayStackForTests } from '@/shell/overlayStack';
import {
  areDrawingElementListsEqual,
  clearAllSessionDrafts,
  getPageCommentDraft,
  listDrawingBoardDrafts,
} from '@/shell/sessionDrafts';
import { ShellAiReportDialog } from '@/shell/ShellAiReportDialog';
import { ShellMacroDialog } from '@/shell/ShellMacroDialog';
import { executeUiPaletteAction } from '@/shell/uiPaletteActions';
import { useAppStore } from '@/store/appStore';
import { AttachmentsView } from '@/views/AttachmentsView';
import { CalendarAddDialog, type CalendarAddInitial } from '@/views/CalendarAddDialog';
import { PdfViewer } from '@/views/m10a/pdf/PdfViewer';
import { PdfTabView } from '@/views/PdfTabView';
import { ExtensionSourceModal } from '@/views/SettingsM7Dialogs';

function drawStrokeOnCanvas(offset = 0) {
  fireEvent.click(screen.getByTestId('drawing-tool-freedraw'));
  const canvas = screen.getByTestId('drawing-svg-canvas');
  const makePtr = (type: string, x: number, y: number) => {
    const e = new MouseEvent(type, { bubbles: true, clientX: x, clientY: y });
    Object.defineProperty(e, 'pointerType', { value: 'mouse' });
    Object.defineProperty(e, 'pressure', { value: 0.5 });
    return e;
  };
  fireEvent(canvas, makePtr('pointerdown', 30 + offset, 30 + offset));
  fireEvent(canvas, makePtr('pointermove', 80 + offset, 60 + offset));
  fireEvent(canvas, makePtr('pointermove', 130 + offset, 95 + offset));
  fireEvent(canvas, makePtr('pointerup', 130 + offset, 95 + offset));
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

function makeRect(id: string, x = 16): DrawingElementDto {
  return {
    id,
    kind: 'rect',
    x,
    y: 20,
    width: 64,
    height: 40,
    strokeColor: '#ff7a66',
    strokeWidth: 2,
    opacity: 100,
    points: [],
  };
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

function makePage(
  id: string,
  title: string,
  blockText: string,
  blockId?: string,
  extra: Partial<PageDetail> = {},
): PageDetail {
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
    ...extra,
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

  it('DrawingBoardModal asks via InlineConfirm across Esc, scrim, button, and Android Back, restores focus to stage/field after button click (N4, N6), and closes clean boards at once', async () => {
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

    // Dirty board: Esc, scrim, Close button, and Android Back all ask first via InlineConfirm.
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
        const closeBtn = screen.getByTestId('drawing-close-btn');
        closeBtn.focus();
        fireEvent.click(closeBtn);
      } else {
        act(() => {
          expect(handleAndroidBack()).toBe(true);
        });
      }

      expect(useAppStore.getState().drawingBoardOpen).toBe(true);
      const ask = screen.getByTestId('drawing-discard-confirm');
      const discardBtn = screen.getByTestId('drawing-discard-btn');
      const keepBtn = screen.getByTestId('drawing-discard-keep');
      expect(ask).toHaveClass('sp-confirm');
      expect(ask).toHaveTextContent('Discard your changes?');
      // N4: InlineConfirm button order (danger Discard before safe Keep editing, safe focused).
      const buttons = within(ask).getAllByRole('button');
      expect(buttons[0]).toBe(discardBtn);
      expect(buttons[1]).toBe(keepBtn);
      expect(keepBtn).toHaveFocus();

      expect(screen.getAllByTestId('drawing-discard-confirm')).toHaveLength(1);

      if (how === 'esc' || how === 'back') {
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

      // N6: After clicking Close -> Keep editing, focus lands on the stage (never <body>),
      // so stage keyboard shortcuts (Ctrl+Z) work immediately!
      if (how === 'button') {
        const stage = screen.getByTestId('drawing-ink-stage');
        expect(document.activeElement).toBe(stage);
        fireEvent.keyDown(document.activeElement!, { key: 'z', ctrlKey: true });
        expect(drawingElementCount()).toBe(0);
        // Redo back to 1 element for the next iteration.
        fireEvent.keyDown(document.activeElement!, { key: 'z', ctrlKey: true, shiftKey: true });
        expect(drawingElementCount()).toBe(1);
      }
    }

    // N6: If a form input (filename) was the last work field used before clicking Close -> Keep editing,
    // focus returns to that input instead of <body>.
    const filenameInput = screen.getByTestId('drawing-filename-input');
    filenameInput.focus();
    fireEvent.focusIn(filenameInput);
    const closeBtn = screen.getByTestId('drawing-close-btn');
    closeBtn.focus();
    fireEvent.click(closeBtn);
    fireEvent.click(screen.getByTestId('drawing-discard-keep'));
    expect(document.activeElement).toBe(filenameInput);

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

  it('CalendarAddDialog, ShellAiReportDialog, ShellMacroDialog, ExtensionSourceModal, and FolderActionModal follow the unified InlineConfirm & one-line rule (N4, N6)', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });

    // ---- CalendarAddDialog ----
    {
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

      fireEvent.keyDown(window, { key: 'Escape' });
      expect(handleClose).toHaveBeenCalledTimes(1);

      openInitial = { date: '2026-12-22', startTime: '10:00', allDay: false };
      handleClose.mockClear();
      rerender(<CalendarAddDialog initial={openInitial} onClose={handleClose} />);

      const titleInput = screen.getByTestId('calendar-add-title-input');
      titleInput.focus();
      fireEvent.focusIn(titleInput);
      fireEvent.change(titleInput, { target: { value: 'Spotkanie o żółwiach i źdźbłach' } });

      for (const how of ['esc', 'scrim', 'close', 'cancel', 'back'] as const) {
        if (how === 'esc') {
          fireEvent.keyDown(window, { key: 'Escape' });
        } else if (how === 'scrim') {
          clickModalScrim();
        } else if (how === 'close') {
          const btn = screen.getByTestId('calendar-add-close-btn');
          btn.focus();
          fireEvent.click(btn);
        } else if (how === 'cancel') {
          const btn = screen.getByTestId('calendar-add-cancel-btn');
          btn.focus();
          fireEvent.click(btn);
        } else {
          act(() => {
            expect(handleAndroidBack()).toBe(true);
          });
        }

        expect(handleClose).not.toHaveBeenCalled();
        const ask = screen.getByTestId('calendar-add-discard-confirm');
        expect(ask).toHaveClass('sp-confirm');
        expect(ask).toHaveTextContent('Discard your changes?');
        const keepBtn = screen.getByTestId('calendar-add-discard-keep');
        expect(keepBtn).toHaveFocus();

        fireEvent.click(screen.getByTestId('calendar-add-close-btn'));
        expect(screen.getAllByTestId('calendar-add-discard-confirm')).toHaveLength(1);
        expect(handleClose).not.toHaveBeenCalled();

        if (how === 'esc') {
          fireEvent.keyDown(keepBtn, { key: 'Escape' });
        } else {
          fireEvent.click(keepBtn);
        }
        expect(screen.queryByTestId('calendar-add-discard-confirm')).toBeNull();
        expect(document.activeElement).toBe(titleInput);
        expect(titleInput).toHaveValue('Spotkanie o żółwiach i źdźbłach');
      }

      fireEvent.click(screen.getByTestId('calendar-add-cancel-btn'));
      fireEvent.click(screen.getByTestId('calendar-add-discard-btn'));
      expect(handleClose).toHaveBeenCalledTimes(1);
      unmount();
    }

    // ---- ShellAiReportDialog ----
    {
      const { unmount } = render(<ShellAiReportDialog />);

      act(() => {
        useAppStore.getState().openAiReportDialog({
          responseText: 'Odpowiedź modelu',
          promptText: 'Pytanie o łódź',
          modelName: 'TestModel',
          placeCode: 'chat',
        });
      });
      fireEvent.keyDown(window, { key: 'Escape' });
      expect(useAppStore.getState().aiReportTarget).toBeNull();

      act(() => {
        useAppStore.getState().openAiReportDialog({
          responseText: 'Odpowiedź modelu',
          promptText: 'Pytanie o łódź',
          modelName: 'TestModel',
          placeCode: 'chat',
        });
      });
      const commentBox = screen.getByTestId('ai-report-comment');
      commentBox.focus();
      fireEvent.focusIn(commentBox);
      fireEvent.change(commentBox, {
        target: { value: 'Zmyślony cytat z żółwiem ąćęłńóśźż' },
      });

      for (const how of ['esc', 'scrim', 'button', 'back'] as const) {
        if (how === 'esc') {
          fireEvent.keyDown(window, { key: 'Escape' });
        } else if (how === 'scrim') {
          clickModalScrim();
        } else if (how === 'button') {
          const btn = screen.getByTestId('ai-report-close');
          btn.focus();
          fireEvent.click(btn);
        } else {
          act(() => {
            expect(handleAndroidBack()).toBe(true);
          });
        }

        expect(useAppStore.getState().aiReportTarget).not.toBeNull();
        const ask = screen.getByTestId('ai-report-discard-confirm');
        expect(ask).toHaveClass('sp-confirm');
        expect(ask).toHaveTextContent('Discard your changes?');
        const keepBtn = screen.getByTestId('ai-report-discard-keep');
        expect(keepBtn).toHaveFocus();

        if (how === 'esc') {
          fireEvent.keyDown(keepBtn, { key: 'Escape' });
        } else {
          fireEvent.click(keepBtn);
        }
        expect(screen.queryByTestId('ai-report-discard-confirm')).toBeNull();
        expect(document.activeElement).toBe(commentBox);
      }

      fireEvent.keyDown(window, { key: 'Escape' });
      fireEvent.click(screen.getByTestId('ai-report-discard-btn'));
      expect(useAppStore.getState().aiReportTarget).toBeNull();
      unmount();
    }

    // ---- ShellMacroDialog & ExtensionSourceModal unified wording ----
    {
      useAppStore.setState({ macroDialog: { mode: 'manage' }, userMacros: [] });
      const macroView = render(<ShellMacroDialog />);
      fireEvent.click(screen.getByTestId('macro-new-btn'));
      const macroTemplate = screen.getByTestId('macro-template');
      macroTemplate.focus();
      fireEvent.focusIn(macroTemplate);
      fireEvent.change(macroTemplate, {
        target: { value: 'Treść makra o żółwiu' },
      });
      fireEvent.keyDown(window, { key: 'Escape' });
      const macroAsk = screen.getByTestId('macro-discard-confirm');
      expect(macroAsk).toHaveClass('sp-confirm');
      expect(macroAsk).toHaveTextContent('Discard your changes?');
      fireEvent.click(screen.getByTestId('macro-discard-keep'));
      expect(document.activeElement).toBe(macroTemplate);
      macroView.unmount();
      useAppStore.setState({ macroDialog: null });

      const onCloseExt = vi.fn();
      const extView = render(
        <ExtensionSourceModal
          open
          extensionId="ext-1"
          name="Test Ext"
          builtIn={false}
          customized={false}
          initialSource="-- init"
          saving={false}
          error={null}
          onSave={async () => true}
          onRestore={async () => {}}
          onClose={onCloseExt}
        />,
      );
      fireEvent.change(screen.getByTestId('extension-source-textarea'), {
        target: { value: '-- changed' },
      });
      fireEvent.keyDown(window, { key: 'Escape' });
      const extAsk = screen.getByTestId('extension-source-discard');
      expect(extAsk).toHaveClass('sp-confirm');
      expect(extAsk).toHaveTextContent('Discard your changes?');
      extView.unmount();
    }

    // ---- One-line name form (FolderActionModal) closes without a question ----
    {
      const { unmount } = render(<FolderActionModal />);
      act(() => {
        useAppStore.getState().setFolderModal({ mode: 'create-folder' });
      });
      fireEvent.change(screen.getByRole('textbox'), { target: { value: 'Katalog źdźbła' } });
      fireEvent.keyDown(window, { key: 'Escape' });
      expect(useAppStore.getState().folderModal).toBeNull();
      unmount();
    }
  });

  it('prevents mid-flight save/submit races with Esc, Close, and Discard in CalendarAddDialog and DrawingBoardModal (N5)', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });

    // 1. CalendarAddDialog: Submit starts -> while addTask request runs, Esc and Cancel do not open discard or close early.
    const origAddTask = useAppStore.getState().addTask;
    const origSaveDrawing = useAppStore.getState().saveDrawing;
    let resolveAddTask!: () => void;
    useAppStore.setState({
      addTask: vi.fn(
        () =>
          new Promise<void>((resolve) => {
            resolveAddTask = resolve;
          }),
      ) as never,
    });

    const onCloseCal = vi.fn();
    const calView = render(
      <CalendarAddDialog
        initial={{ date: '2026-12-22', startTime: '10:00', allDay: false }}
        onClose={onCloseCal}
      />,
    );
    fireEvent.change(screen.getByTestId('calendar-add-title-input'), {
      target: { value: 'Wpis w locie' },
    });
    fireEvent.click(screen.getByTestId('calendar-add-submit-btn'));

    // While in flight: Esc and Cancel must NOT open the discard prompt or close the dialog.
    fireEvent.keyDown(window, { key: 'Escape' });
    fireEvent.click(screen.getByTestId('calendar-add-cancel-btn'));
    expect(screen.queryByTestId('calendar-add-discard-confirm')).toBeNull();
    expect(onCloseCal).not.toHaveBeenCalled();

    await act(async () => {
      resolveAddTask();
    });
    expect(onCloseCal).toHaveBeenCalledTimes(1);
    calView.unmount();

    // 2. DrawingBoardModal: Save running -> Esc and Close wait until save finishes; after save, board is clean.
    let resolveSave!: (v: { path: string }) => void;
    useAppStore.setState({
      saveDrawing: vi.fn(
        () =>
          new Promise<{ path: string }>((resolve) => {
            resolveSave = resolve;
          }),
      ) as never,
    });

    const drawView = render(<DrawingBoardModal />);
    act(() => {
      useAppStore.getState().openDrawingBoard();
    });
    drawStrokeOnCanvas();
    fireEvent.click(screen.getByTestId('drawing-save-btn'));

    fireEvent.keyDown(window, { key: 'Escape' });
    fireEvent.click(screen.getByTestId('drawing-close-btn'));
    expect(screen.queryByTestId('drawing-discard-confirm')).toBeNull();
    expect(useAppStore.getState().drawingBoardOpen).toBe(true);

    await act(async () => {
      resolveSave({ path: 'assets/zapisany.svg' });
    });
    expect(screen.queryByTestId('drawing-unsaved-badge')).toBeNull();
    drawView.unmount();
    useAppStore.setState({ addTask: origAddTask, saveDrawing: origSaveDrawing });
  });

  it('isolates drawing stashes per target note/path without overwriting, restores back to own note via chip, allows empty open-drawing, keeps theme flips clean after save, guards disk changes, and resets via real openVault (N1, N9, Later #2)', async () => {
    const savedScenes = new Map<string, DrawingSceneDto>([
      ['assets/istniejący-żółw.svg', makeScene('assets/istniejący-żółw.svg', [makeRect('r1')])],
    ]);
    const pageA = makePage('Notatka-A.md', 'Notatka A', 'Treść A');
    const pageB = makePage('Notatka-B.md', 'Notatka B', 'Treść B');
    const client = new BrulionClient(createMockTransport({ language: 'pl' }));
    const origCall = client.call.bind(client);
    vi.spyOn(client, 'call').mockImplementation((async (method: string, params: unknown) => {
      if (method === 'page.read') {
        const pid = (params as { pageId: string }).pageId;
        if (pid === 'Notatka-A.md') return pageA;
        if (pid === 'Notatka-B.md') return pageB;
      }
      if (method === 'drawing.read') {
        const p = (params as { path: string }).path;
        return savedScenes.get(p) ?? null;
      }
      if (method === 'drawing.save') {
        const p = params as {
          path: string;
          elements: DrawingElementDto[];
          darkBacking: boolean;
          insertIntoPageId?: string;
        };
        savedScenes.set(
          p.path,
          makeScene(p.path, p.elements, { darkBacking: p.darkBacking }),
        );
        return { path: p.path };
      }
      return (origCall as (m: string, p: unknown) => Promise<unknown>)(method, params);
    }) as typeof client.call);

    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });

    // ---- N9: Saving a new drawing and flipping theme keeps the board clean ----
    let view = render(<DrawingBoardModal />);
    act(() => {
      useAppStore.getState().openDrawingBoard({ insertIntoPageId: 'Notatka-A.md' });
    });
    drawStrokeOnCanvas();
    expect(screen.getByTestId('drawing-unsaved-badge')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('drawing-save-btn'));
    await waitFor(() => expect(screen.queryByTestId('drawing-unsaved-badge')).toBeNull());
    // Flip app theme dark -> light -> dark: board must stay clean!
    act(() => {
      useAppStore.setState((s) => ({ dark: !s.dark }));
    });
    expect(screen.queryByTestId('drawing-unsaved-badge')).toBeNull();
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);

    // ---- N1: Draw for Note A, palette interrupts -> switch to Note B -> "Draw" opens empty board + chip ----
    await act(async () => {
      await useAppStore.getState().openPage('Notatka-A.md');
    });
    act(() => {
      useAppStore.getState().openDrawingBoard({ insertIntoPageId: 'Notatka-A.md' });
    });
    drawStrokeOnCanvas(0);
    expect(drawingElementCount()).toBe(1);
    act(() => {
      useAppStore.getState().setPaletteOpen(true);
    });
    view.unmount();

    await act(async () => {
      await useAppStore.getState().openPage('Notatka-B.md');
    });
    act(() => {
      useAppStore.getState().openDrawingBoard({ insertIntoPageId: 'Notatka-B.md' });
    });
    view = render(<DrawingBoardModal />);
    // Board for Note B is EMPTY (not Note A's drawing!), and chip offers to restore Note A's drawing!
    expect(drawingElementCount()).toBe(0);
    expect(screen.queryByTestId('drawing-unsaved-badge')).toBeNull();
    const restoreChipInB = screen.getByTestId('drawing-stash-restore');
    expect(restoreChipInB).toHaveTextContent('Notatka-A');

    // Draw 2 strokes in Note B and interrupt again -> BOTH Note A's and Note B's stashes exist!
    drawStrokeOnCanvas(10);
    drawStrokeOnCanvas(35);
    expect(drawingElementCount()).toBe(2);
    act(() => {
      useAppStore.getState().setPaletteOpen(true);
    });
    view.unmount();

    // Also edit existing `assets/istniejący-żółw.svg` (1 rect + 1 stroke = 2 elements) and interrupt -> 3 distinct stashes coexist!
    act(() => {
      useAppStore.getState().openDrawingBoard({ path: 'assets/istniejący-żółw.svg', insertIntoPageId: null });
    });
    view = render(<DrawingBoardModal />);
    await waitFor(() => expect(drawingElementCount()).toBe(1));
    drawStrokeOnCanvas(20);
    expect(drawingElementCount()).toBe(2);
    act(() => {
      useAppStore.getState().setPaletteOpen(true);
    });
    view.unmount();
    expect(listDrawingBoardDrafts(useAppStore.getState().vaultPath)).toHaveLength(3);

    // `app command open-drawing` (IPC) opens an EMPTY board even when activePageId ('Notatka-B.md') has a stash!
    act(() => {
      executeUiPaletteAction('open-drawing', { fromIpc: true });
    });
    view = render(<DrawingBoardModal />);
    expect(drawingElementCount()).toBe(0);
    expect(screen.queryByTestId('drawing-unsaved-badge')).toBeNull();

    // Clicking the restore chip for Note A brings back Note A's 1-stroke drawing AND navigates/targets Note A (never Note B)!
    const allChips = [
      screen.getByTestId('drawing-stash-restore'),
      screen.getByTestId('drawing-stash-restore-1'),
      screen.getByTestId('drawing-stash-restore-2'),
    ];
    const noteAChip = allChips.find((el) => el.textContent?.includes('Notatka-A'))!;
    expect(noteAChip).toBeTruthy();
    await act(async () => {
      fireEvent.click(noteAChip);
    });
    await waitFor(() => expect(drawingElementCount()).toBe(1));
    expect(useAppStore.getState().activePageId).toBe('Notatka-A.md');
    expect(useAppStore.getState().drawingInsertTargetPageId).toBe('Notatka-A.md');

    const callSpy = client.call as unknown as ReturnType<typeof vi.fn>;
    callSpy.mockClear();
    fireEvent.click(screen.getByTestId('drawing-save-btn'));
    await waitFor(() => expect(screen.queryByTestId('drawing-unsaved-badge')).toBeNull());
    expect(callSpy).toHaveBeenCalledWith(
      'drawing.save',
      expect.objectContaining({ insertIntoPageId: 'Notatka-A.md' }),
    );
    act(() => {
      useAppStore.getState().closeDrawingBoard();
    });
    view.unmount();

    // ---- Later #2: Existing drawing `assets/istniejący-żółw.svg` changed on disk while stashed ----
    // Simulate sync updating `assets/istniejący-żółw.svg` on disk from 1 rect to 3 rects!
    savedScenes.set(
      'assets/istniejący-żółw.svg',
      makeScene('assets/istniejący-żółw.svg', [
        makeRect('r1', 16),
        makeRect('r2', 120),
        makeRect('r3', 220),
      ]),
    );
    act(() => {
      useAppStore.getState().openDrawingBoard({ path: 'assets/istniejący-żółw.svg', insertIntoPageId: null });
    });
    view = render(<DrawingBoardModal />);
    // Newer 3-element disk scene is shown clean rather than overwritten silently by the 2-element stash!
    await waitFor(() => expect(drawingElementCount()).toBe(3));
    expect(screen.queryByTestId('drawing-unsaved-badge')).toBeNull();
    const diskChangedChip = screen.getByTestId('drawing-stash-disk-changed');
    expect(diskChangedChip).toBeInTheDocument();

    // Clicking "Restore draft" explicitly loads the 2-element draft as dirty against the new disk baseline.
    fireEvent.click(diskChangedChip);
    expect(drawingElementCount()).toBe(2);
    expect(screen.getByTestId('drawing-unsaved-badge')).toBeInTheDocument();
    view.unmount();

    // ---- Real `openVault` switch resets drawingBoardOpen via createVaultScopedResetState ----
    const vaultAPath = useAppStore.getState().vaultPath;
    await act(async () => {
      await useAppStore.getState().openVault('/vault-other');
    });
    expect(useAppStore.getState().vaultPath).toBe('/vault-other');
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);
    expect(listDrawingBoardDrafts('/vault-other')).toHaveLength(0);

    await act(async () => {
      await useAppStore.getState().openVault(vaultAPath);
    });
    // Note B's 2-stroke stash in vaultAPath is still intact!
    expect(
      listDrawingBoardDrafts(vaultAPath).some((d) => d.insertTargetPageId === 'Notatka-B.md'),
    ).toBe(true);
  });

  it('compares element references first during transforms on a 5,000-point scene without JSON.stringify (N7)', () => {
    const strokes: DrawingElementDto[] = Array.from({ length: 50 }, (_, sIdx) => {
      const points: DrawingPointDto[] = Array.from({ length: 100 }, (__, pIdx) => ({
        x: sIdx * 10 + pIdx * 0.5,
        y: sIdx * 6 + Math.sin(pIdx) * 12,
        pressure: 0.5,
      }));
      return {
        id: `stroke-${sIdx}`,
        kind: 'freedraw',
        x: sIdx * 10,
        y: sIdx * 6,
        width: 50,
        height: 24,
        strokeColor: '#ff7a66',
        strokeWidth: 3,
        opacity: 100,
        points,
      };
    });

    const stringifySpy = vi.spyOn(JSON, 'stringify');
    expect(areDrawingElementListsEqual(strokes, [...strokes])).toBe(true);

    // Move 1 stroke across 100 pointer-move frames: 49 strokes keep reference identity, 1 changes x/points.
    for (let frame = 1; frame <= 100; frame++) {
      const moved = strokes.map((el, idx) =>
        idx === 49
          ? {
              ...el,
              x: el.x + frame,
              points: el.points.map((p) => ({ ...p, x: p.x + frame })),
            }
          : el,
      );
      expect(areDrawingElementListsEqual(moved, strokes)).toBe(false);
    }
    expect(stringifySpy).not.toHaveBeenCalled();
  });

  it('preserves CommentsPanel drafts and whole-page filterTargetDismissed across remounts without writing block ^id (N2)', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'pl' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });

    const pageA = makePage('Notatka-A.md', 'Notatka A', 'Akapit o żółwiu', 'blk-a1');
    const pageB = makePage('Notatka-B.md', 'Notatka B', 'Akapit o gęślach', 'blk-b1');
    const origAddPageComment = useAppStore.getState().addPageComment;
    const origRunEditorCommand = useAppStore.getState().runEditorCommand;
    const addPageComment = vi.fn(async () => {});
    const runEditorCommand = vi.fn(async () => ({ blockId: 'minted-id' }));

    useAppStore.setState({
      vaultPath: '/vault-pl',
      activeDestination: 'page',
      activePageId: pageA.id,
      activePage: pageA,
      activePageComments: { pageId: pageA.id, threads: [], openCount: 0 },
      commentsBlockFilter: { pageId: pageA.id, blockId: 'blk-a1' },
      addPageComment: addPageComment as never,
      runEditorCommand: runEditorCommand as never,
    });

    let commentsView = render(<CommentsPanel />);
    expect(screen.getByTestId('comment-target-block-label')).toHaveTextContent('Akapit o żółwiu');

    // User clicks "Comment on the whole page instead" (`comment-target-clear`), types a draft, and closes inspector.
    fireEvent.click(screen.getByTestId('comment-target-clear'));
    expect(screen.queryByTestId('comment-target-block-label')).toBeNull();
    fireEvent.change(screen.getByTestId('comment-body-input'), {
      target: { value: 'Uwaga do całej strony o żółwiu ąćęłńóśźż' },
    });
    commentsView.unmount();

    // Remounting CommentsPanel with `commentsBlockFilter` still active MUST keep `filterTargetDismissed === true`!
    commentsView = render(<CommentsPanel />);
    expect(screen.getByTestId('comment-body-input')).toHaveValue(
      'Uwaga do całej strony o żółwiu ąćęłńóśźż',
    );
    expect(screen.queryByTestId('comment-target-block-label')).toBeNull();
    expect(screen.getByTestId('comment-draft-restored')).toBeInTheDocument();

    // Another note does not show Note A's draft.
    act(() => {
      useAppStore.setState({
        activePageId: pageB.id,
        activePage: pageB,
        activePageComments: { pageId: pageB.id, threads: [], openCount: 0 },
      });
    });
    expect(screen.getByTestId('comment-body-input')).toHaveValue('');

    // Return to Note A and send: comment goes to the whole page (`blockId: undefined`), never minting/attaching `blk-a1`!
    act(() => {
      useAppStore.setState({
        activePageId: pageA.id,
        activePage: pageA,
        activePageComments: { pageId: pageA.id, threads: [], openCount: 0 },
      });
    });
    await act(async () => {
      fireEvent.click(screen.getByTestId('comment-submit-btn'));
    });
    expect(runEditorCommand).not.toHaveBeenCalled();
    expect(addPageComment).toHaveBeenCalledWith({
      pageId: 'Notatka-A.md',
      body: 'Uwaga do całej strony o żółwiu ąćęłńóśźż',
      quote: undefined,
      blockId: undefined,
    });
    expect(screen.getByTestId('comment-body-input')).toHaveValue('');
    commentsView.unmount();
    useAppStore.setState({
      addPageComment: origAddPageComment,
      runEditorCommand: origRunEditorCommand,
    });
  });

  it('scrubs comment drafts and drawing stashes of encrypted and inline-span notes on manual and automatic lock while keeping plain notes (N3)', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'pl' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });

    const secretPage = makePage('Tajna.md', 'Tajna', 'Tajny tekst o żółwiu', 'blk-s1', {
      encrypted: true,
      unlocked: true,
    });
    const spanPage = makePage('Ze-spanem.md', 'Ze spanem', 'Zwykły i tajny span', 'blk-p1', {
      encrypted: false,
    });
    const plainPage = makePage('Zwykła.md', 'Zwykła', 'Jawny tekst', 'blk-u1', {
      encrypted: false,
    });

    useAppStore.setState({
      vaultPath: '/vault-sec',
      pagesMeta: [
        { id: 'Tajna.md', title: 'Tajna', encrypted: true } as never,
        { id: 'Ze-spanem.md', title: 'Ze spanem', encrypted: false } as never,
        { id: 'Zwykła.md', title: 'Zwykła', encrypted: false } as never,
      ],
    });

    // 1. Write comment draft on plain note `Zwykła.md`.
    useAppStore.setState({
      activeDestination: 'page',
      activePageId: plainPage.id,
      activePage: plainPage,
      activePageEncryption: null,
      activePageComments: { pageId: plainPage.id, threads: [], openCount: 0 },
    });
    let commentsView = render(<CommentsPanel />);
    fireEvent.change(screen.getByTestId('comment-body-input'), {
      target: { value: 'Jawny komentarz zostaje' },
    });
    commentsView.unmount();

    // 2. Write comment draft on inline-encrypted-span note `Ze-spanem.md`.
    useAppStore.setState({
      activePageId: spanPage.id,
      activePage: spanPage,
      activePageEncryption: {
        pageId: spanPage.id,
        isEncrypted: false,
        isUnlocked: true,
        keyringCount: 1,
        inlineSpans: [{ index: 0, line: 0, hint: '', unlocked: true, decryptedText: 'sekret' }] as never,
      } as never,
      activePageComments: { pageId: spanPage.id, threads: [], openCount: 0 },
    });
    commentsView = render(<CommentsPanel />);
    fireEvent.change(screen.getByTestId('comment-quote-input'), {
      target: { value: 'sekret ze spanu' },
    });
    fireEvent.change(screen.getByTestId('comment-body-input'), {
      target: { value: 'Komentarz do tajnego spanu' },
    });
    commentsView.unmount();

    // 3. Open encrypted note `Tajna.md`, keep BOTH CommentsPanel AND dirty DrawingBoardModal mounted when automatic lock fires!
    useAppStore.setState({
      activePageId: secretPage.id,
      activePage: secretPage,
      activePageEncryption: null,
      activePageComments: { pageId: secretPage.id, threads: [], openCount: 0 },
    });
    commentsView = render(<CommentsPanel />);
    fireEvent.change(screen.getByTestId('comment-body-input'), {
      target: { value: 'Tajny komentarz do Tajna.md' },
    });
    const drawView = render(<DrawingBoardModal />);
    act(() => {
      useAppStore.getState().openDrawingBoard({ insertIntoPageId: 'Tajna.md' });
    });
    drawStrokeOnCanvas();
    expect(drawingElementCount()).toBe(1);

    // Mock `lock.activity` triggering an automatic idle lock!
    vi.spyOn(client, 'call').mockImplementation((async (method: string) => {
      if (method === 'lock.activity') {
        return {
          enabled: true,
          locked: true,
          pinConfigured: true,
          encryptedVault: false,
          failedAttempts: 0,
          retryAfterMs: 0,
          keyringCount: 0,
        };
      }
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
      await useAppStore.getState().reportLockActivity('tick');
    });
    drawView.unmount();

    // Encrypted & inline-span comment drafts AND Tajna.md's drawing stash are scrubbed; plain note's draft stays!
    expect(getPageCommentDraft('/vault-sec', 'Tajna.md')).toBeNull();
    expect(getPageCommentDraft('/vault-sec', 'Ze-spanem.md')).toBeNull();
    expect(getPageCommentDraft('/vault-sec', 'Zwykła.md')?.body).toBe('Jawny komentarz zostaje');
    expect(listDrawingBoardDrafts('/vault-sec')).toHaveLength(0);

    // Unlocking App Lock PIN does NOT resurrect the scrubbed encrypted-note drawing board!
    await act(async () => {
      await useAppStore.getState().unlockVault('1234');
    });
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);
    commentsView.unmount();
  });

  it('isolates PdfViewer sticky-note drafts per page and anchor without leaking quotes, keeps drafts when persistAnnotation fails, and preserves PdfTabView & AttachmentsView drafts (N8, Later #1)', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'pl' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });
    useAppStore.setState({ vaultPath: '/vault-pl' });

    // ---- 1. PdfViewer per-anchor isolation (N8) & failed-save draft retention (Later #1) ----
    let cbId = 1;
    let failNextVisualSave = false;
    (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__ = {
      invoke: vi.fn(async (cmd: string) => {
        if (cmd === 'plugin:event|listen') return cbId++;
        if (cmd === 'pdf_inspect') return { pageCount: 3, outline: [], annotations: [] };
        if (cmd === 'pdf_render_page') {
          return {
            totalPages: 3,
            width: 600,
            height: 800,
            plainText: '',
            textSpans: [],
            outline: [],
            annotations: [],
          };
        }
        if (cmd === 'pdf_add_visual_annotation') {
          if (failNextVisualSave) {
            failNextVisualSave = false;
            throw new Error('Disk full');
          }
          return { ok: true };
        }
        if (cmd === 'pdf_add_annotation') return { ok: true, annotationsCount: 1 };
        return undefined;
      }),
      convertFileSrc: vi.fn((p: string) => `asset://localhost/${encodeURIComponent(p)}`),
      transformCallback: vi.fn(() => cbId++),
      unregisterCallback: vi.fn(),
    };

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
    const page1 = screen.getByTestId('pdf-page-1');
    vi.spyOn(page1, 'getBoundingClientRect').mockReturnValue({
      left: 0,
      top: 0,
      width: 600,
      height: 800,
      right: 600,
      bottom: 800,
      x: 0,
      y: 0,
      toJSON: () => ({}),
    });

    // Click at anchor A (120, 160 -> 0.2, 0.2) and type draft A.
    fireEvent.mouseUp(page1, { clientX: 120, clientY: 160 });
    fireEvent.change(screen.getByTestId('pdf-note-text'), {
      target: { value: 'Notatka przy akapicie X o żółwiu' },
    });
    // Dismiss popover via Escape.
    fireEvent.keyDown(screen.getByTestId('pdf-note-text'), { key: 'Escape' });
    expect(screen.queryByTestId('pdf-note-card')).toBeNull();

    // Clicking elsewhere at anchor B (480, 640 -> 0.8, 0.8) starts EMPTY and does NOT destroy draft A!
    fireEvent.mouseUp(page1, { clientX: 480, clientY: 640 });
    expect(screen.getByTestId('pdf-note-text')).toHaveValue('');
    expect(screen.queryByTestId('pdf-note-draft-restored')).toBeNull();
    fireEvent.keyDown(screen.getByTestId('pdf-note-text'), { key: 'Escape' });

    // Clicking back at anchor A (122, 162 -> within anchor tolerance) restores draft A!
    fireEvent.mouseUp(page1, { clientX: 122, clientY: 162 });
    expect(screen.getByTestId('pdf-note-text')).toHaveValue('Notatka przy akapicie X o żółwiu');
    expect(screen.getByTestId('pdf-note-draft-restored')).toBeInTheDocument();

    // Leaving the PDF view with the card open and opening another PDF does not leak it; returning reopens it.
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
    expect(screen.getByTestId('pdf-note-text')).toHaveValue('Notatka przy akapicie X o żółwiu');

    // Later #1: A failed save (`pdf_add_visual_annotation` throws) MUST NOT lose the draft!
    failNextVisualSave = true;
    await act(async () => {
      fireEvent.click(screen.getByTestId('pdf-note-save-btn'));
    });
    await waitFor(() => expect(screen.getByTestId('pdf-note-card')).toBeInTheDocument());
    expect(screen.getByTestId('pdf-note-text')).toHaveValue('Notatka przy akapicie X o żółwiu');

    // Subsequent successful save clears the draft.
    await act(async () => {
      fireEvent.click(screen.getByTestId('pdf-note-save-btn'));
    });
    await waitFor(() => expect(screen.queryByTestId('pdf-note-card')).toBeNull());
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

    // ---- 2. PdfTabView & AttachmentsView per-PDF drafts ----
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
    fireEvent.change(await screen.findByTestId('pdf-cite-input'), {
      target: { value: 'Wniosek o żółwiach błotnych' },
    });
    tabView.unmount();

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

    let attView = render(<AttachmentsView />);
    const card1 = await screen.findByTestId('attachment-card-att-1');
    fireEvent.click(within(card1).getByRole('button', { name: 'raport-łódź.pdf' }));
    fireEvent.change(await screen.findByTestId('pdf-ann-text-input'), {
      target: { value: 'Adnotacja do sekcji źdźbła' },
    });
    attView.unmount();

    attView = render(<AttachmentsView />);
    const card2 = await screen.findByTestId('attachment-card-att-2');
    fireEvent.click(within(card2).getByRole('button', { name: 'drugi.pdf' }));
    expect(await screen.findByTestId('pdf-ann-text-input')).toHaveValue('');
    fireEvent.click(
      within(screen.getByTestId('attachment-card-att-1')).getByRole('button', {
        name: 'raport-łódź.pdf',
      }),
    );
    expect(await screen.findByTestId('pdf-ann-text-input')).toHaveValue(
      'Adnotacja do sekcji źdźbła',
    );
    await act(async () => {
      fireEvent.click(screen.getByTestId('pdf-ann-submit-btn'));
    });
    await waitFor(() => expect(screen.getByTestId('pdf-ann-text-input')).toHaveValue(''));
    attView.unmount();
  });
});
