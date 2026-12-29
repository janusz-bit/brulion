import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type {
  AttachmentItem,
  DrawingElementDto,
  DrawingPointDto,
  DrawingSaveParams,
  DrawingSceneDto,
  PageDetail,
  ShellEvent,
} from '@/rpc';
import { BrulionClient, createMockTransport, loadBrowserParity } from '@/rpc';
import { handleAndroidBack } from '@/shell/androidBack';
import { CommentsPanel } from '@/shell/CommentsPanel';
import * as draftFlush from '@/shell/draftFlush';
import { DrawingBoardModal } from '@/shell/DrawingBoardModal';
import { FolderActionModal } from '@/shell/FolderActionModal';
import { resetOverlayStackForTests } from '@/shell/overlayStack';
import {
  areDrawingElementListsEqual,
  clearAllSessionDrafts,
  getPageCommentDraft,
  listDrawingDrafts,
  unsavedDrafts,
} from '@/shell/sessionDrafts';
import { ShellAiReportDialog } from '@/shell/ShellAiReportDialog';
import { ShellMacroDialog } from '@/shell/ShellMacroDialog';
import { useUnsavedSources } from '@/shell/sourceSaves';
import { executeUiPaletteAction } from '@/shell/uiPaletteActions';
import { useAppStore } from '@/store/appStore';
import { drawingFile, refuseReplacing } from '@/test/drawingFiles';
import { AttachmentsView } from '@/views/AttachmentsView';
import { CalendarAddDialog, type CalendarAddInitial } from '@/views/CalendarAddDialog';
import { PdfViewer } from '@/views/m10a/pdf/PdfViewer';
import { PdfTabView } from '@/views/PdfTabView';
import { ExtensionSourceModal } from '@/views/SettingsM7Dialogs';

/** The drawing board as `AppShell` mounts it (`renderLazyModal`): only while it is open. */
function MountedBoard() {
  const open = useAppStore((s) => s.drawingBoardOpen);
  return open ? <DrawingBoardModal /> : null;
}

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
  return drawingFile({
    path,
    width: 800,
    height: 480,
    darkBacking: false,
    elements,
    ...extra,
  });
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

    const { unmount } = render(<MountedBoard />);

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

    const drawView = render(<MountedBoard />);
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
        } & Pick<DrawingSaveParams, 'expectedHash' | 'onlyNew'>;
        refuseReplacing(savedScenes.get(p.path), p);
        const saved = makeScene(p.path, p.elements, { darkBacking: p.darkBacking });
        savedScenes.set(p.path, saved);
        return { path: p.path, hash: saved.hash };
      }
      return (origCall as (m: string, p: unknown) => Promise<unknown>)(method, params);
    }) as typeof client.call);

    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });

    // ---- N9: Saving a new drawing and flipping theme keeps the board clean ----
    let view = render(<MountedBoard />);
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
    view = render(<MountedBoard />);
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
    view = render(<MountedBoard />);
    await waitFor(() => expect(drawingElementCount()).toBe(1));
    drawStrokeOnCanvas(20);
    expect(drawingElementCount()).toBe(2);
    act(() => {
      useAppStore.getState().setPaletteOpen(true);
    });
    view.unmount();
    expect(listDrawingDrafts(useAppStore.getState().vaultPath)).toHaveLength(3);

    // `app command open-drawing` (IPC) opens an EMPTY board even when activePageId ('Notatka-B.md') has a stash!
    act(() => {
      executeUiPaletteAction('open-drawing', { fromIpc: true });
    });
    view = render(<MountedBoard />);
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
    view = render(<MountedBoard />);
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
    expect(listDrawingDrafts('/vault-other')).toHaveLength(0);

    await act(async () => {
      await useAppStore.getState().openVault(vaultAPath);
    });
    // Note B's 2-stroke stash in vaultAPath is still intact!
    expect(
      listDrawingDrafts(vaultAPath).some((d) => d.insertTargetPageId === 'Notatka-B.md'),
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
    const drawView = render(<MountedBoard />);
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
    expect(listDrawingDrafts('/vault-sec')).toHaveLength(0);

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

  it('covers R1–R5 and Later items: same-target chip restore keeps subsequent strokes, unlock resumes exact draftId, Discard on chip switch deletes outgoing draft, plain SVG survives lock while encrypted note is active, never-unlocked inline spans keep comment drafts, saved-once new drawings check disk changes, same-note chips show distinct times, and useDiscardConfirm scopes focusin to its own dialog', async () => {
    const savedScenes = new Map<string, DrawingSceneDto>([
      ['assets/zwykły.svg', makeScene('assets/zwykły.svg', [makeRect('base-r1', 16)])],
    ]);
    const client = new BrulionClient(createMockTransport({ language: 'pl' }));
    const origCall = client.call.bind(client);
    let locked = false;
    vi.spyOn(client, 'call').mockImplementation((async (method: string, params: unknown) => {
      if (method === 'drawing.read') {
        const p = (params as { path: string }).path;
        return savedScenes.get(p) ?? null;
      }
      if (method === 'drawing.save') {
        const p = params as {
          path: string;
          width: number;
          height: number;
          elements: DrawingElementDto[];
          darkBacking: boolean;
          paperPattern?: string;
          paperSpacing?: number;
        } & Pick<DrawingSaveParams, 'expectedHash' | 'onlyNew'>;
        refuseReplacing(savedScenes.get(p.path), p);
        const saved = makeScene(p.path, p.elements, {
          width: p.width,
          height: p.height,
          darkBacking: p.darkBacking,
          paperPattern: p.paperPattern,
          paperSpacing: p.paperSpacing,
        });
        savedScenes.set(p.path, saved);
        return { path: p.path, hash: saved.hash };
      }
      if (method === 'lock.lock') {
        locked = true;
        return { locked: true };
      }
      if (method === 'lock.unlock') {
        locked = false;
        return { unlocked: true, retryAfterMs: 0, failedAttempts: 0 };
      }
      if (method === 'lock.status') {
        return {
          enabled: true,
          locked,
          pinConfigured: true,
          encryptedVault: false,
          failedAttempts: 0,
          retryAfterMs: 0,
          keyringCount: locked ? 0 : 1,
        };
      }
      if (method === 'encryption.lockNote') {
        return { ok: true, keyringCount: 0 };
      }
      return (origCall as (m: string, p: unknown) => Promise<unknown>)(method, params);
    }) as typeof client.call);

    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });

    // ---- R1 (same-target untargeted board): restore loose draft on untargeted board, draw more, interrupt -> new stroke kept! ----
    const boardView = render(<MountedBoard />);
    act(() => {
      useAppStore.getState().openDrawingBoard({ insertIntoPageId: null });
    });
    drawStrokeOnCanvas(5);
    expect(drawingElementCount()).toBe(1);
    act(() => {
      useAppStore.getState().setPaletteOpen(true);
    });
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);

    // Reopen untargeted board (starts empty, offers chip for the 1-stroke untargeted draft), restore it, draw a 2nd stroke, interrupt!
    act(() => {
      useAppStore.getState().openDrawingBoard({ insertIntoPageId: null });
    });
    expect(drawingElementCount()).toBe(0);
    await act(async () => {
      fireEvent.click(screen.getByTestId('drawing-stash-restore'));
    });
    expect(drawingElementCount()).toBe(1);
    drawStrokeOnCanvas(25);
    expect(drawingElementCount()).toBe(2);
    // R2 on untargeted board: lock and unlock brings back the 2-stroke untargeted board (not an empty board)!
    await act(async () => {
      await useAppStore.getState().lockVault();
    });
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);
    await act(async () => {
      await useAppStore.getState().unlockVault('1234');
    });
    expect(useAppStore.getState().drawingBoardOpen).toBe(true);
    expect(drawingElementCount()).toBe(2);
    // Discard the untargeted board cleanly to move on.
    fireEvent.click(screen.getByTestId('drawing-close-btn'));
    fireEvent.click(screen.getByTestId('drawing-discard-btn'));
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);
    expect(listDrawingDrafts(useAppStore.getState().vaultPath)).toHaveLength(0);

    // ---- R1 + R2 + R3 + Later #2 (two drafts of Note A: distinct time labels, unlock resumes newer draftId, Discard on chip switch deletes outgoing) ----
    await act(async () => {
      await useAppStore.getState().openPage('Notatka-A.md');
    });
    let nowMs = 1_766_400_000_000;
    const dateNowSpy = vi.spyOn(Date, 'now').mockImplementation(() => nowMs);

    act(() => {
      useAppStore.getState().openDrawingBoard({ insertIntoPageId: 'Notatka-A.md' });
    });
    drawStrokeOnCanvas(4);
    expect(drawingElementCount()).toBe(1);
    act(() => {
      useAppStore.getState().setPaletteOpen(true);
    });

    // Advance 5 minutes and open a second fresh board on Note A (`open-drawing` IPC), draw 3 strokes!
    nowMs += 5 * 60 * 1000;
    act(() => {
      executeUiPaletteAction('open-drawing', { fromIpc: true });
    });
    expect(drawingElementCount()).toBe(0);
    drawStrokeOnCanvas(12);
    drawStrokeOnCanvas(24);
    drawStrokeOnCanvas(36);
    expect(drawingElementCount()).toBe(3);

    // R2: Lock and unlock while the 3-stroke second draft is open on Note A -> unlocks back to the 3-stroke draft (NOT the older 1-stroke stash)!
    await act(async () => {
      await useAppStore.getState().lockVault();
    });
    await act(async () => {
      await useAppStore.getState().unlockVault('1234');
    });
    expect(drawingElementCount()).toBe(3);

    // Interrupt the 3-stroke draft too, then open a 3rd fresh board on Note A -> 2 chips for Note A must have distinct time labels!
    act(() => {
      useAppStore.getState().setPaletteOpen(true);
    });
    nowMs += 5 * 60 * 1000;
    act(() => {
      executeUiPaletteAction('open-drawing', { fromIpc: true });
    });
    const chipA0 = screen.getByTestId('drawing-stash-restore');
    const chipA1 = screen.getByTestId('drawing-stash-restore-1');
    expect(chipA0.textContent).not.toBe(chipA1.textContent);
    expect(chipA0.textContent).toMatch(/\d{1,2}:\d{2}/);
    expect(chipA1.textContent).toMatch(/\d{1,2}:\d{2}/);
    dateNowSpy.mockRestore();

    // R3: Draw 1 temporary stroke on the 3rd board, click chipA1 (the 1-stroke draft), and confirm "Discard" ->
    // the 3rd board's temporary stroke is discarded and NEVER re-offered as a chip; only the 3-stroke draft remains as a chip!
    drawStrokeOnCanvas(50);
    expect(drawingElementCount()).toBe(1);
    fireEvent.click(chipA1);
    expect(screen.getByTestId('drawing-discard-confirm')).toBeInTheDocument();
    await act(async () => {
      fireEvent.click(screen.getByTestId('drawing-discard-btn'));
    });
    expect(drawingElementCount()).toBe(1);
    expect(screen.queryByTestId('drawing-stash-restore-1')).toBeNull();
    expect(screen.getByTestId('drawing-stash-restore')).toBeInTheDocument();

    // R1 on same-note chip restore: draw another stroke on the restored 1-stroke Note A draft (now 2 elem.) and interrupt via navigate -> both strokes kept!
    drawStrokeOnCanvas(62);
    expect(drawingElementCount()).toBe(2);
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'calendar' });
    });
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);
    const noteADraftCounts = listDrawingDrafts(useAppStore.getState().vaultPath).map(
      (d) => d.history[d.historyIndex]?.length ?? 0,
    );
    expect(noteADraftCounts.sort()).toEqual([2, 3]);
    clearAllSessionDrafts();

    // ---- R4: Editing existing plain `assets/zwykły.svg` while an encrypted note is active survives lock & unlock! ----
    const secretPage = makePage('Tajna.md', 'Tajna', 'Tajna treść', 'blk-sec', {
      encrypted: true,
      unlocked: true,
    });
    useAppStore.setState({
      activeDestination: 'page',
      activePageId: secretPage.id,
      activePage: secretPage,
      pagesMeta: [{ id: 'Tajna.md', title: 'Tajna', encrypted: true } as never],
    });
    act(() => {
      useAppStore.getState().openDrawingBoard({ path: 'assets/zwykły.svg' });
    });
    await waitFor(() => expect(drawingElementCount()).toBe(1));
    drawStrokeOnCanvas(18);
    expect(drawingElementCount()).toBe(2);
    await act(async () => {
      await useAppStore.getState().lockVault();
    });
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);
    expect(listDrawingDrafts(useAppStore.getState().vaultPath)).toHaveLength(1);
    await act(async () => {
      await useAppStore.getState().unlockVault('1234');
    });
    expect(useAppStore.getState().drawingBoardOpen).toBe(true);
    await waitFor(() => expect(drawingElementCount()).toBe(2));
    fireEvent.click(screen.getByTestId('drawing-close-btn'));
    fireEvent.click(screen.getByTestId('drawing-discard-btn'));

    // ---- Later #1: New drawing saved once (`activeDrawingPath` null, `filePath` saved) checks disk changes on restore! ----
    useAppStore.setState({
      activeDestination: 'page',
      activePageId: 'Notatka-A.md',
      activePage: makePage('Notatka-A.md', 'Notatka A', 'Jawna treść', 'blk-a'),
      pagesMeta: [{ id: 'Notatka-A.md', title: 'Notatka A', encrypted: false } as never],
    });
    act(() => {
      useAppStore.getState().openDrawingBoard({ insertIntoPageId: 'Notatka-A.md' });
    });
    fireEvent.change(screen.getByTestId('drawing-filename-input'), {
      target: { value: 'assets/nowy-raz-zapisany.svg' },
    });
    drawStrokeOnCanvas(8);
    fireEvent.click(screen.getByTestId('drawing-save-btn'));
    await waitFor(() => expect(screen.queryByTestId('drawing-unsaved-badge')).toBeNull());
    // Draw a 2nd stroke after saving and interrupt!
    drawStrokeOnCanvas(28);
    expect(drawingElementCount()).toBe(2);
    act(() => {
      useAppStore.getState().setPaletteOpen(true);
    });
    // Disk file changes via sync (4 elements on disk now)!
    savedScenes.set(
      'assets/nowy-raz-zapisany.svg',
      makeScene('assets/nowy-raz-zapisany.svg', [
        makeRect('s1', 10),
        makeRect('s2', 50),
        makeRect('s3', 90),
        makeRect('s4', 130),
      ]),
    );
    await act(async () => {
      useAppStore.getState().openDrawingBoard({ insertIntoPageId: 'Notatka-A.md' });
    });
    await waitFor(() => expect(drawingElementCount()).toBe(4));
    expect(screen.queryByTestId('drawing-unsaved-badge')).toBeNull();
    expect(screen.getByTestId('drawing-stash-disk-changed')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('drawing-stash-disk-changed'));
    expect(drawingElementCount()).toBe(2);
    expect(screen.getByTestId('drawing-unsaved-badge')).toBeInTheDocument();

    // ---- Later #3: `useDiscardConfirm` scopes `focusin` to its own dialog only ----
    const reportView = render(<ShellAiReportDialog />);
    act(() => {
      useAppStore.getState().openAiReportDialog({
        responseText: 'Odpowiedź',
        promptText: 'Pytanie',
        modelName: 'TestModel',
        placeCode: 'chat',
      });
    });
    const reportTextarea = screen.getByTestId('ai-report-comment') as HTMLTextAreaElement;
    reportTextarea.focus();
    expect(document.activeElement).toBe(reportTextarea);
    act(() => {
      useAppStore.setState({ aiReportTarget: null });
    });
    reportView.unmount();

    fireEvent.click(screen.getByTestId('drawing-close-btn'));
    fireEvent.click(screen.getByTestId('drawing-discard-keep'));
    expect(document.activeElement).toBe(screen.getByTestId('drawing-ink-stage'));
    fireEvent.click(screen.getByTestId('drawing-close-btn'));
    fireEvent.click(screen.getByTestId('drawing-discard-btn'));
    boardView.unmount();

    // ---- R5: A note with a never-unlocked encrypted passage keeps its comment draft across remounts and locks ----
    const neverUnlockedSpanPage = makePage(
      'Mieszana.md',
      'Mieszana',
      'Jawny akapit obok zamkniętego szyfru',
      'blk-m1',
      { encrypted: false },
    );
    useAppStore.setState({
      vaultPath: '/vault-r5',
      activeDestination: 'page',
      activePageId: neverUnlockedSpanPage.id,
      activePage: neverUnlockedSpanPage,
      activePageComments: { pageId: neverUnlockedSpanPage.id, threads: [], openCount: 0 },
      activePageEncryption: {
        pageId: neverUnlockedSpanPage.id,
        isEncrypted: false,
        isUnlocked: false,
        keyringCount: 0,
        inlineSpans: [{ index: 0, line: 0, hint: 'hasło', unlocked: false }] as never,
      } as never,
    });
    let commentsView = render(<CommentsPanel />);
    fireEvent.change(screen.getByTestId('comment-body-input'), {
      target: { value: 'Komentarz do jawnej części z żółwiem' },
    });
    commentsView.unmount();

    expect(getPageCommentDraft('/vault-r5', 'Mieszana.md')?.body).toBe(
      'Komentarz do jawnej części z żółwiem',
    );
    await act(async () => {
      await useAppStore.getState().lockVault();
    });
    // Never unlocked -> draft survives lock!
    expect(getPageCommentDraft('/vault-r5', 'Mieszana.md')?.body).toBe(
      'Komentarz do jawnej części z żółwiem',
    );
    await act(async () => {
      await useAppStore.getState().unlockVault('1234');
    });

    // Remount CommentsPanel -> draft is restored; now unlock the inline span and THEN lock it -> dropped on unlocked -> locked transition!
    commentsView = render(<CommentsPanel />);
    expect(screen.getByTestId('comment-body-input')).toHaveValue(
      'Komentarz do jawnej części z żółwiem',
    );
    act(() => {
      useAppStore.setState({
        activePageEncryption: {
          pageId: neverUnlockedSpanPage.id,
          isEncrypted: false,
          isUnlocked: true,
          keyringCount: 1,
          inlineSpans: [
            { index: 0, line: 0, hint: 'hasło', unlocked: true, decryptedText: 'sekret' },
          ] as never,
        } as never,
      });
    });
    await act(async () => {
      await useAppStore.getState().lockEncryptedNote('Mieszana.md');
    });
    expect(getPageCommentDraft('/vault-r5', 'Mieszana.md')).toBeNull();
    expect(screen.getByTestId('comment-body-input')).toHaveValue('');
    commentsView.unmount();
  });

});

// ---- Drawing drafts: one map in the session (round 3: S1–S4) --------------------------------------

const VAULTS = ['/vault-1', '/vault-2'] as const;

/** The ids of the elements a notebook's drafts hold (what its restore chips bring back). */
function draftElementIds(vault: string): Set<string> {
  const out = new Set<string>();
  for (const draft of listDrawingDrafts(vault)) {
    for (const el of draft.history[draft.historyIndex] ?? []) out.add(el.id);
  }
  return out;
}

/** The ids of the elements on the open board. */
function boardElementIds(): Set<string> {
  if (!useAppStore.getState().drawingBoardOpen) return new Set();
  const canvas = screen.queryByTestId('drawing-svg-canvas');
  if (!canvas) return new Set();
  return new Set(
    Array.from(canvas.querySelectorAll('[data-element-id]')).map(
      (el) => el.getAttribute('data-element-id') ?? '',
    ),
  );
}

/** Whether "Insert into note" is ticked (`null`: the board is for no note). */
function insertTick(): boolean | null {
  return screen.queryByTestId<HTMLInputElement>('drawing-insert-checkbox')?.checked ?? null;
}

/** Draws one stroke and answers its element id. */
function drawNewStroke(offset = 0): string {
  const before = boardElementIds();
  drawStrokeOnCanvas(offset);
  const added = [...boardElementIds()].filter((id) => !before.has(id));
  expect(added).toHaveLength(1);
  return added[0]!;
}

async function settle() {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
}

interface DrawingEnv {
  client: BrulionClient;
  /** Per notebook: the drawing files on disk. */
  disk: Map<string, Map<string, DrawingSceneDto>>;
  /** Drawings and pages whose read fails, and methods that fail. */
  failReads: Set<string>;
  /** Methods whose next answer is kept back (`holdNext`). */
  holds: Map<string, { until: Promise<void>; taken: 'now' | 'later' }>;
  /** How many answers are kept back now. */
  waiting: number;
  /** `note ← drawing`: what saves put into notes. */
  embeds: string[];
  /** The strokes of the saves answered so far. */
  savedIds: Set<string>;
  /** The shell forgets every key, as at the first call after their time is over. */
  expireKeys: () => void;
  /** An event of the shell. */
  tell: (event: ShellEvent) => void;
  sim: {
    vault: string;
    appLocked: boolean;
    keyring: number;
    secretUnlocked: boolean;
    /** The encrypted passage of `SPAN_NOTE` is unlocked. */
    spanUnlocked: boolean;
    nextActivity: 'none' | 'lock' | 'expire';
    pinConfigured: boolean;
    /** Off when Settings keep no key (the keyring's time is 0): its count then stays 0. */
    rememberKeys: boolean;
  };
}

const SECRET = 'Tajna.md';
const SPAN_NOTE = 'Zdanie.md';
const FILE = 'assets/plik.svg';
const EXCALIDRAW = 'Szkice/plan.excalidraw';
const IMPORTED = 'assets/plan.svg';

/**
 * Keeps back the answer to the next call of `method` until the function returned is called: the
 * shell takes the call at once and only its answer is late, or (`'later'`) the shell itself takes
 * it after the calls sent meanwhile, as its mutex keeps no order.
 */
function holdNext(
  env: DrawingEnv,
  method: string,
  taken: 'now' | 'later' = 'now',
): () => Promise<void> {
  let release = () => {};
  const until = new Promise<void>((resolve) => {
    release = resolve;
  });
  env.holds.set(method, { until, taken });
  return async () => {
    env.holds.delete(method);
    release();
    await settle();
  };
}

/** Starts something in the app and lets run all that waits for no answer kept back. */
async function run(start: () => unknown) {
  await act(async () => {
    void Promise.resolve(start()).catch(() => {});
  });
  await settle();
}

async function startDrawingEnv(): Promise<DrawingEnv> {
  const env: DrawingEnv = {
    client: new BrulionClient(createMockTransport({ language: 'en' })),
    disk: new Map(VAULTS.map((v) => [v, new Map([[FILE, makeScene(FILE, [])]])])),
    failReads: new Set(),
    holds: new Map(),
    waiting: 0,
    embeds: [],
    savedIds: new Set(),
    expireKeys: () => forgetKeys(),
    tell: () => {},
    sim: {
      vault: '',
      appLocked: false,
      keyring: 0,
      secretUnlocked: false,
      spanUnlocked: false,
      nextActivity: 'none',
      pinConfigured: true,
      rememberKeys: true,
    },
  };
  const { sim } = env;
  const lockStatus = () => ({
    enabled: true,
    locked: sim.appLocked,
    pinConfigured: sim.pinConfigured,
    encryptedVault: false,
    failedAttempts: 0,
    retryAfterMs: 0,
    // Each notebook has a lock of its own: its hint tells whose status this is.
    hint: `PIN of ${sim.vault}`,
    keyringCount: sim.keyring,
  });
  const forgetKeys = () => {
    sim.keyring = 0;
    sim.secretUnlocked = false;
    sim.spanUnlocked = false;
  };
  const unlockWithKey = () => {
    sim.keyring = sim.rememberKeys ? 1 : 0;
  };
  const page = (pageId: string) =>
    makePage(
      pageId,
      pageId.replace(/\.md$/, ''),
      `Body of ${pageId}`,
      `blk-${pageId}`,
      pageId === SECRET ? { encrypted: true, unlocked: sim.secretUnlocked && !sim.appLocked } : {},
    );
  const origCall = env.client.call.bind(env.client) as (m: string, p: unknown) => Promise<unknown>;
  const answer = async (method: string, params: unknown): Promise<unknown> => {
    const p = (params ?? {}) as Record<string, unknown>;
    switch (method) {
      case 'vault.open':
      case 'vault.create': {
        // The shell forgets every key when another notebook opens, and keeps them when the same
        // one is opened again (`same_vault_refresh`).
        const res = (await origCall(method, params)) as { path: string };
        if (res.path !== sim.vault) forgetKeys();
        sim.vault = res.path;
        if (!env.disk.has(res.path)) env.disk.set(res.path, new Map());
        return res;
      }
      case 'page.read':
        if (env.failReads.has(p.pageId as string)) throw new Error('Page not found');
        return page(p.pageId as string);
      case 'pages.listMeta':
        return {
          pages: ['NoteA.md', 'NoteB.md', SPAN_NOTE, SECRET].map((id) => ({
            id,
            title: id.replace(/\.md$/, ''),
            encrypted: id === SECRET,
          })),
        };
      case 'page.backlinks':
        return { linked: [], unlinked: [], outgoing: [], outgoingUnlinked: [] };
      case 'page.outline':
        return { items: [] };
      case 'encryption.encryptNote':
        return { ok: true, pageId: p.pageId, path: p.pageId, page: page(p.pageId as string) };
      case 'encryption.encryptInline':
        return { ok: true, page: page(p.pageId as string) };
      case 'encryption.decryptInline':
        sim.spanUnlocked = p.pageId === SPAN_NOTE;
        unlockWithKey();
        return { ok: true, page: page(p.pageId as string) };
      case 'encryption.unlockNote':
        sim.secretUnlocked = true;
        unlockWithKey();
        return { ok: true, keyringCount: sim.keyring, page: page(p.pageId as string) };
      case 'encryption.lockNote':
        forgetKeys();
        return { ok: true, keyringCount: 0 };
      case 'encryption.status': {
        const pageId = p.pageId as string;
        return {
          pageId,
          path: pageId,
          hint: '',
          isEncryptedNote: pageId === SECRET,
          isUnlocked: pageId === SECRET && sim.secretUnlocked,
          keyringCount: sim.keyring,
          inlineSpans:
            pageId === SPAN_NOTE
              ? [
                  {
                    index: 0,
                    line: 0,
                    unlocked: sim.spanUnlocked,
                    ...(sim.spanUnlocked ? { decryptedText: 'tajne zdanie o żółwiu' } : {}),
                  },
                ]
              : [],
        };
      }
      case 'drawing.list':
        return {
          drawings: [...(env.disk.get(sim.vault)?.keys() ?? []), EXCALIDRAW].map((path) => ({
            path,
            name: path.split('/').pop() ?? path,
            isExcalidraw: path === EXCALIDRAW,
            elementCount: 0,
            sizeBytes: 1,
          })),
        };
      case 'drawing.read': {
        const path = p.path as string;
        if (env.failReads.has(path)) throw new Error(`cannot read ${path}`);
        return env.disk.get(sim.vault)?.get(path) ?? null;
      }
      case 'drawing.importExcalidraw':
        env.disk.get(sim.vault)?.set(IMPORTED, makeScene(IMPORTED, [makeRect('z-excalidraw')]));
        return { path: IMPORTED, elementCount: 1 };
      case 'drawing.save': {
        const { path, elements, insertIntoPageId, expectedHash, onlyNew, ...rest } =
          params as DrawingSceneDto & Pick<DrawingSaveParams, 'insertIntoPageId' | 'expectedHash' | 'onlyNew'>;
        const files = env.disk.get(sim.vault);
        refuseReplacing(files?.get(path), { expectedHash, onlyNew });
        const saved = makeScene(path, elements, rest);
        files?.set(path, saved);
        if (insertIntoPageId) env.embeds.push(`${insertIntoPageId} ← ${path}`);
        return { path, hash: saved.hash };
      }
      case 'lock.lock':
        sim.appLocked = true;
        forgetKeys();
        return { locked: true };
      case 'lock.unlock':
        sim.appLocked = false;
        return { unlocked: true, retryAfterMs: 0, failedAttempts: 0 };
      case 'lock.status':
        if (env.failReads.has(method)) throw new Error('no answer');
        return lockStatus();
      case 'lock.configure':
        sim.pinConfigured = true;
        return lockStatus();
      case 'lock.activity': {
        if (sim.nextActivity === 'lock') {
          sim.appLocked = true;
          forgetKeys();
        } else if (sim.nextActivity === 'expire') {
          forgetKeys();
        }
        sim.nextActivity = 'none';
        return lockStatus();
      }
      default:
        return origCall(method, params);
    }
  };
  vi.spyOn(env.client, 'call').mockImplementation((async (method: string, params: unknown) => {
    const held = env.holds.get(method);
    env.holds.delete(method);
    const wait = async () => {
      env.waiting += 1;
      await held?.until;
      env.waiting -= 1;
    };
    if (held?.taken === 'later') await wait();
    let saved = false;
    try {
      const res = await answer(method, params);
      saved = method === 'drawing.save';
      return res;
    } finally {
      if (held?.taken === 'now') await wait();
      if (saved) {
        for (const el of (params as DrawingSceneDto).elements) env.savedIds.add(el.id);
      }
    }
  }) as typeof env.client.call);

  const subscribe = env.client.onAny.bind(env.client);
  vi.spyOn(env.client, 'onAny').mockImplementation((listener) => {
    env.tell = listener;
    return subscribe(listener);
  });

  await act(async () => {
    await useAppStore.getState().bootstrap(env.client);
    await useAppStore.getState().openVault('/vault-1');
  });
  return env;
}

async function openBoardFor(pageId: string | null) {
  if (pageId) {
    await run(() => useAppStore.getState().openPage(pageId));
    if (pageId === SECRET) {
      await run(() => useAppStore.getState().unlockEncryptedNote(SECRET, 'hasło'));
    }
  }
  act(() => {
    useAppStore.getState().openDrawingBoard({ insertIntoPageId: pageId });
  });
  await settle();
}

async function openFileBoard() {
  await run(() => useAppStore.getState().openDrawingBoard({ path: FILE }));
}

function putBoardAside() {
  act(() => {
    useAppStore.getState().setPaletteOpen(true);
  });
  act(() => {
    useAppStore.getState().setPaletteOpen(false);
  });
}

async function switchNotebook(path: string) {
  await run(() => useAppStore.getState().openVault(path));
}

describe('Drawing drafts — one map in the session', () => {
  beforeEach(() => {
    localStorage.clear();
    clearAllSessionDrafts();
    resetOverlayStackForTests();
  });

  afterEach(() => {
    vi.useRealTimers();
    cleanup();
    useAppStore.getState().dispose();
    clearAllSessionDrafts();
    resetOverlayStackForTests();
    vi.restoreAllMocks();
  });

  it('a lock drops what holds an unlocked secret in every notebook, closes its board, and keeps plain work (S1)', async () => {
    const env = await startDrawingEnv();
    render(<MountedBoard />);

    await openBoardFor('NoteA.md');
    const plain = drawNewStroke(0);
    putBoardAside();

    await openBoardFor(SECRET);
    const secret = drawNewStroke(10);
    putBoardAside();
    // A comment quoting the decrypted text.
    useAppStore.setState({
      activePageComments: { pageId: SECRET, threads: [], openCount: 0 } as never,
    });
    const comments = render(<CommentsPanel />);
    fireEvent.change(screen.getByTestId('comment-quote-input'), {
      target: { value: 'odszyfrowany cytat o żółwiu' },
    });
    comments.unmount();
    expect(getPageCommentDraft('/vault-1', SECRET)?.quote).toBe('odszyfrowany cytat o żółwiu');

    // Another notebook, a lock there, and back: the keys of notebook 1 are gone, so is its secret.
    await switchNotebook('/vault-2');
    await act(async () => {
      await useAppStore.getState().lockVault();
    });
    await act(async () => {
      await useAppStore.getState().unlockVault('1234');
    });
    await switchNotebook('/vault-1');
    expect(draftElementIds('/vault-1').has(secret)).toBe(false);
    expect(getPageCommentDraft('/vault-1', SECRET)).toBeNull();
    expect(draftElementIds('/vault-1').has(plain)).toBe(true);

    // "Lock all notes" from the remote control with the secret's board open: nothing stays on screen.
    await openBoardFor(SECRET);
    const second = drawNewStroke(20);
    await act(async () => {
      executeUiPaletteAction('lock-all-notes', { fromIpc: true });
    });
    await settle();
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);
    expect(screen.queryByTestId('drawing-svg-canvas')).toBeNull();
    expect(draftElementIds('/vault-1').has(second)).toBe(false);

    // One note's lock with its board open and saved (clean): the drawing leaves the screen too.
    await openBoardFor(SECRET);
    drawNewStroke(30);
    await act(async () => {
      fireEvent.click(screen.getByTestId('drawing-save-btn'));
    });
    await settle();
    expect(screen.queryByTestId('drawing-unsaved-badge')).toBeNull();
    await act(async () => {
      await useAppStore.getState().lockEncryptedNote(SECRET);
    });
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);
    expect(screen.queryByTestId('drawing-svg-canvas')).toBeNull();

    // The keys expire: the shell says so only through the keyring count.
    await openBoardFor(SECRET);
    const third = drawNewStroke(40);
    putBoardAside();
    expect(draftElementIds('/vault-1').has(third)).toBe(true);
    env.sim.nextActivity = 'expire';
    await act(async () => {
      await useAppStore.getState().reportLockActivity('tick');
    });
    expect(draftElementIds('/vault-1').has(third)).toBe(false);
    expect(draftElementIds('/vault-1').has(plain)).toBe(true);

    // One note's lock while Settings keep no key (no count to fall): the lock itself drops it.
    env.sim.rememberKeys = false;
    await openBoardFor(SECRET);
    const fourth = drawNewStroke(50);
    putBoardAside();
    expect(draftElementIds('/vault-1').has(fourth)).toBe(true);
    await act(async () => {
      await useAppStore.getState().lockEncryptedNote(SECRET);
    });
    expect(draftElementIds('/vault-1').has(fourth)).toBe(false);
    expect(draftElementIds('/vault-1').has(plain)).toBe(true);
  });

  it('a lock because the time was over hides it until the note is unlocked, with its board', async () => {
    const env = await startDrawingEnv();
    render(<MountedBoard />);
    await openBoardFor(SECRET);
    const stroke = drawNewStroke(0);
    const timeOver = () =>
      run(() => {
        env.expireKeys();
        env.tell({ type: 'encryption.locked', timeOver: true });
      });
    const unlock = () => run(() => useAppStore.getState().unlockEncryptedNote(SECRET, 'hasło'));

    await timeOver();
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);
    expect(draftElementIds('/vault-1').has(stroke)).toBe(false);
    await unlock();
    expect(boardElementIds()).toEqual(new Set([stroke]));

    // Put aside: the chip has it again, and no board opens by itself.
    putBoardAside();
    await timeOver();
    expect(draftElementIds('/vault-1').has(stroke)).toBe(false);
    await unlock();
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);
    expect(draftElementIds('/vault-1').has(stroke)).toBe(true);

    // Locked by hand while it is hidden: gone.
    await timeOver();
    await run(() => useAppStore.getState().lockEncryptedNote());
    await unlock();
    expect(draftElementIds('/vault-1').has(stroke)).toBe(false);
  });

  it.each([
    ['a first stroke', false],
    ['a stroke on an unsaved board', true],
  ])('%s that a pointer is at goes with the lock of its note, and is not in sight', async (_what, isUnsaved) => {
    const env = await startDrawingEnv();
    render(<MountedBoard />);
    const beginStroke = async () => {
      await openBoardFor(SECRET);
      const before = isUnsaved ? 1 : 0;
      if (isUnsaved) {
        drawNewStroke(0);
        // (Drawn for the secret note, whatever the tick says now.)
        fireEvent.click(screen.getByTestId('drawing-insert-checkbox'));
      }
      const canvas = screen.getByTestId('drawing-svg-canvas');
      // (jsdom's pointer events have no place.)
      fireEvent(canvas, new MouseEvent('pointerdown', { bubbles: true, clientX: 200, clientY: 200 }));
      fireEvent(canvas, new MouseEvent('pointermove', { bubbles: true, clientX: 260, clientY: 240 }));
      expect(boardElementIds().size).toBe(before + 1);
    };
    const kept = () => unsavedDrafts().filter(({ kind }) => kind === 'drawing');

    // The time is over: what there was of the drawing is hidden, with the stroke.
    await beginStroke();
    await run(() => {
      env.expireKeys();
      env.tell({ type: 'encryption.locked', timeOver: true });
    });
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);
    expect(listDrawingDrafts('/vault-1')).toEqual([]);
    expect(kept().map(({ hidden }) => hidden)).toEqual(isUnsaved ? [true] : []);
    if (isUnsaved) {
      await run(() => useAppStore.getState().unlockEncryptedNote(SECRET, 'hasło'));
      expect(boardElementIds().size).toBe(2);
      putBoardAside();
    }

    // Locked by hand, and the whole app: gone.
    for (const lock of [
      () => useAppStore.getState().lockEncryptedNote(SECRET),
      () => useAppStore.getState().lockVault(),
    ]) {
      clearAllSessionDrafts();
      await beginStroke();
      await run(lock);
      expect(useAppStore.getState().drawingBoardOpen).toBe(false);
      expect(kept()).toEqual([]);
    }
  });

  it('a first stroke for an open secret note stays when another drawing is opened under it', async () => {
    await startDrawingEnv();
    render(<MountedBoard />);
    await openBoardFor(SECRET);
    const canvas = screen.getByTestId('drawing-svg-canvas');
    // (jsdom's pointer events have no place.)
    fireEvent(canvas, new MouseEvent('pointerdown', { bubbles: true, clientX: 200, clientY: 200 }));
    fireEvent(canvas, new MouseEvent('pointermove', { bubbles: true, clientX: 260, clientY: 240 }));
    await openFileBoard();
    expect(listDrawingDrafts('/vault-1').map(({ secret }) => secret)).toEqual([true]);
  });

  it.each([
    ['all it holds was sent', false],
    ['a stroke came after it', true],
  ])('a save that finds the notes\' time over: %s, and the unlock brings the board on the file it wrote', async (_what, drawsOn) => {
    const env = await startDrawingEnv();
    render(<MountedBoard />);
    await openBoardFor(SECRET);
    const strokes = new Set([drawNewStroke(0)]);
    // The shell locks first and tells, then writes the drawing: its answer comes after the lock.
    const answerSave = holdNext(env, 'drawing.save');
    fireEvent.click(screen.getByTestId('drawing-save-btn'));
    if (drawsOn) strokes.add(drawNewStroke(40));
    await run(() => {
      env.expireKeys();
      env.tell({ type: 'encryption.locked', timeOver: true });
    });
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);
    await answerSave();
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);
    expect(draftElementIds('/vault-1')).toEqual(new Set());

    await run(() => useAppStore.getState().unlockEncryptedNote(SECRET, 'hasło'));
    expect(boardElementIds()).toEqual(strokes);
    expect(Boolean(screen.queryByTestId('drawing-unsaved-badge'))).toBe(drawsOn);
    const files = env.disk.get('/vault-1')!;
    const [path] = [...files.keys()].filter((file) => file !== FILE);
    expect(screen.getByTestId('drawing-filename-input')).toHaveValue(path);

    // Its own file: saved in place, not refused as a name that is taken.
    strokes.add(drawNewStroke(80));
    await run(() => fireEvent.click(screen.getByTestId('drawing-save-btn')));
    expect(screen.queryByRole('alert')).toBeNull();
    expect([...files.keys()]).toEqual([FILE, path]);
    expect(new Set(files.get(path!)!.elements.map((el) => el.id))).toEqual(strokes);
  });

  it('a lock by hand while a drawing of the note is saved brings nothing of it back', async () => {
    const env = await startDrawingEnv();
    render(<MountedBoard />);
    await openBoardFor(SECRET);
    drawNewStroke(0);
    const answerSave = holdNext(env, 'drawing.save');
    fireEvent.click(screen.getByTestId('drawing-save-btn'));
    drawNewStroke(40);
    await run(() => useAppStore.getState().lockEncryptedNote(SECRET));
    await answerSave();
    await run(() => useAppStore.getState().unlockEncryptedNote(SECRET, 'hasło'));
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);
    expect(draftElementIds('/vault-1')).toEqual(new Set());
  });

  it('deleting a notebook drops its drafts; a notebook made later at its path starts without them (S1)', async () => {
    await startDrawingEnv();
    render(<MountedBoard />);
    await switchNotebook('/vault-2');
    await openBoardFor('NoteA.md');
    const stroke = drawNewStroke(0);
    useAppStore.setState({
      activePageComments: { pageId: 'NoteA.md', threads: [], openCount: 0 } as never,
    });
    const comments = render(<CommentsPanel />);
    fireEvent.change(screen.getByTestId('comment-body-input'), {
      target: { value: 'komentarz w notatniku 2' },
    });
    comments.unmount();
    await switchNotebook('/vault-1');
    expect(draftElementIds('/vault-2').has(stroke)).toBe(true);

    await act(async () => {
      // Off the list alone, it keeps them with its files.
      await useAppStore.getState().deleteVault('/vault-2');
    });
    expect(draftElementIds('/vault-2').has(stroke)).toBe(true);
    await act(async () => {
      await useAppStore.getState().deleteVault('/vault-2', true);
    });
    await act(async () => {
      await useAppStore.getState().createVault('vault-2', '/vault-2');
    });
    expect(draftElementIds('/vault-2').size).toBe(0);
    expect(getPageCommentDraft('/vault-2', 'NoteA.md')).toBeNull();
  });

  it('Discard before a load that fails leaves a clean board whose next strokes are kept (S2)', async () => {
    const env = await startDrawingEnv();
    render(<MountedBoard />);
    await openBoardFor('NoteA.md');
    const old = drawNewStroke(0);
    env.failReads.add(FILE);

    fireEvent.click(await screen.findByTestId('drawing-load-svg-0'));
    expect(screen.getByTestId('drawing-discard-confirm')).toBeInTheDocument();
    await act(async () => {
      fireEvent.click(screen.getByTestId('drawing-discard-btn'));
    });
    await settle();
    expect(boardElementIds().has(old)).toBe(false);
    expect(draftElementIds('/vault-1').has(old)).toBe(false);

    const next = drawNewStroke(30);
    putBoardAside();
    expect(draftElementIds('/vault-1').has(next)).toBe(true);
    expect(draftElementIds('/vault-1').has(old)).toBe(false);
  });

  it('a save that answers after the board closed keeps what was drawn while it ran (S3)', async () => {
    const env = await startDrawingEnv();
    render(<MountedBoard />);

    await openBoardFor('NoteA.md');
    const saved = drawNewStroke(0);
    let answerSave = holdNext(env, 'drawing.save');
    fireEvent.click(screen.getByTestId('drawing-save-btn'));
    const during = drawNewStroke(30);
    putBoardAside();
    await answerSave();
    expect(draftElementIds('/vault-1').has(during)).toBe(true);

    // Back on its note: the stroke drawn during the save is the only change.
    await openBoardFor('NoteA.md');
    expect(boardElementIds()).toEqual(new Set([saved, during]));
    expect(screen.getByTestId('drawing-unsaved-badge')).toBeInTheDocument();
    putBoardAside();

    // A save that held everything removes the draft once it answers.
    await openBoardFor('NoteB.md');
    const only = drawNewStroke(0);
    answerSave = holdNext(env, 'drawing.save');
    fireEvent.click(screen.getByTestId('drawing-save-btn'));
    putBoardAside();
    expect(draftElementIds('/vault-1').has(only)).toBe(true);
    await answerSave();
    expect(draftElementIds('/vault-1').has(only)).toBe(false);
  });

  it('an old answer about the lock is no expiry of the keys, and a notebook starts without the count of the last one (F1)', async () => {
    const env = await startDrawingEnv();
    render(<MountedBoard />);
    await openBoardFor(SECRET);
    putBoardAside();
    expect(useAppStore.getState().lockStatus.keyringCount).toBe(1);

    // The new notebook's `lock.status` is asked at once and arrives with the slowest of its data.
    const answerLockStatus = holdNext(env, 'lock.status');
    await switchNotebook('/vault-2');
    expect(useAppStore.getState().lockStatus.keyringCount).toBe(0);
    await openBoardFor(SECRET);
    const stroke = drawNewStroke(0);
    expect(useAppStore.getState().lockStatus.keyringCount).toBe(1);
    await answerLockStatus();
    expect(draftElementIds('/vault-2').has(stroke)).toBe(true);
    expect(useAppStore.getState().lockStatus.keyringCount).toBe(1);
    // The rest of that answer — the lock of the notebook just opened — still counts.
    expect(useAppStore.getState().lockStatus.hint).toBe('PIN of /vault-2');
  });

  it.each([
    ['loadLockStatus', 'lock.status', () => useAppStore.getState().loadLockStatus()],
    [
      'loadPageEncryptionStatus',
      'encryption.status',
      () => useAppStore.getState().loadPageEncryptionStatus(SECRET),
    ],
    [
      'encryptInlinePassage',
      'encryption.status',
      () =>
        useAppStore.getState().encryptInlinePassage({ pageId: SECRET, text: 'żółw' } as never),
    ],
    ['refreshCoreData', 'encryption.status', () => useAppStore.getState().refreshCoreData()],
  ])('%s: a count of keys asked for before a note was unlocked drops nothing (F1)', async (_name, method, ask) => {
    const env = await startDrawingEnv();
    render(<MountedBoard />);
    await run(() => useAppStore.getState().openPage(SECRET));
    const answerLate = holdNext(env, method);
    await run(ask);
    expect(env.waiting).toBe(1);
    await openBoardFor(SECRET);
    const stroke = drawNewStroke(0);
    await answerLate();
    expect(boardElementIds().has(stroke)).toBe(true);
    expect(draftElementIds('/vault-1').has(stroke)).toBe(true);
    expect(useAppStore.getState().lockStatus.keyringCount).toBe(1);
  });

  it('decryptInlinePassage: a count of keys asked for before a lock does not bring them back (F1)', async () => {
    const env = await startDrawingEnv();
    await run(() => useAppStore.getState().openPage(SPAN_NOTE));
    const answerLate = holdNext(env, 'encryption.status');
    await run(() =>
      useAppStore.getState().decryptInlinePassage({ pageId: SPAN_NOTE, password: 'hasło' } as never),
    );
    expect(env.waiting).toBe(1);
    await run(() => useAppStore.getState().lockVault());
    await answerLate();
    expect(useAppStore.getState().lockStatus).toMatchObject({ locked: true, keyringCount: 0 });
  });

  // The shell takes its calls in no fixed order, and an answer waits for those it was asked with:
  // these are the orders in which a lock, or keys that are gone, must win — and must not.
  const lockNow = () => useAppStore.getState().lockStatus;

  it('a lock taken after a status asked for later still locks, and no answer on its way opens it (P2)', async () => {
    const env = await startDrawingEnv();
    render(<MountedBoard />);
    await openBoardFor(SECRET);
    const stroke = drawNewStroke(0);
    const takeLock = holdNext(env, 'lock.lock', 'later');
    await run(() => useAppStore.getState().lockVault());
    const answerLast = holdNext(env, 'lock.status');
    await run(() => useAppStore.getState().loadLockStatus());
    await run(() => useAppStore.getState().loadLockStatus());
    expect(lockNow().locked).toBe(false);

    await takeLock();
    expect(lockNow()).toMatchObject({ locked: true, keyringCount: 0 });
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);
    expect(draftElementIds('/vault-1').has(stroke)).toBe(false);
    await answerLast();
    expect(lockNow()).toMatchObject({ locked: true, keyringCount: 0 });
  });

  it('the idle lock is taken as the store takes its answer: a late one locks and clears, one from before the unlock does neither (P2)', async () => {
    const env = await startDrawingEnv();
    render(<MountedBoard />);
    // Locked by the tick, though a status asked for after it was answered first.
    await openBoardFor(SECRET);
    drawNewStroke(0);
    env.sim.nextActivity = 'lock';
    let answerTick = holdNext(env, 'lock.activity', 'later');
    await run(() => useAppStore.getState().reportLockActivity('tick'));
    await run(() => useAppStore.getState().loadLockStatus());
    expect(lockNow().locked).toBe(false);
    await answerTick();
    expect(lockNow()).toMatchObject({ locked: true, keyringCount: 0 });
    expect(useAppStore.getState().activePage?.content).toBe('');
    expect(draftElementIds('/vault-1')).toEqual(new Set());
    await run(() => useAppStore.getState().unlockVault('1234'));

    // A tick's "locked" that arrives after the unlock.
    env.sim.nextActivity = 'lock';
    answerTick = holdNext(env, 'lock.activity');
    await run(() => useAppStore.getState().reportLockActivity('tick'));
    const answerStatus = holdNext(env, 'lock.status');
    await run(() => useAppStore.getState().loadLockStatus());
    await run(() => useAppStore.getState().lockVault());
    await run(() => useAppStore.getState().unlockVault('1234'));
    await openBoardFor(SECRET);
    const stroke = drawNewStroke(10);
    await answerTick();
    await answerStatus();
    expect(lockNow()).toMatchObject({ locked: false, keyringCount: 1 });
    expect(boardElementIds()).toEqual(new Set([stroke]));
    expect(draftElementIds('/vault-1')).toEqual(new Set([stroke]));
  });

  it('keys that are gone stay gone, whatever was asked for since, until a note is unlocked (P2)', async () => {
    const env = await startDrawingEnv();
    render(<MountedBoard />);
    await openBoardFor(SECRET);
    const stroke = drawNewStroke(0);
    env.sim.nextActivity = 'expire';
    const answerTick = holdNext(env, 'lock.activity', 'later');
    await run(() => useAppStore.getState().reportLockActivity('tick'));
    const answerLast = holdNext(env, 'encryption.status');
    await run(() => useAppStore.getState().loadPageEncryptionStatus(SECRET));
    await run(() => useAppStore.getState().loadPageEncryptionStatus(SECRET));
    expect(lockNow().keyringCount).toBe(1);

    await answerTick();
    expect(lockNow().keyringCount).toBe(0);
    expect(draftElementIds('/vault-1').has(stroke)).toBe(false);
    await answerLast();
    expect(lockNow().keyringCount).toBe(0);

    // An unlock taken after a count asked for later: the note is open, and its key counts.
    await run(() => useAppStore.getState().openPage(SECRET));
    const takeUnlock = holdNext(env, 'encryption.unlockNote', 'later');
    await run(() => useAppStore.getState().unlockEncryptedNote(SECRET, 'hasło'));
    await run(() => useAppStore.getState().loadPageEncryptionStatus(SECRET));
    expect(lockNow().keyringCount).toBe(0);
    await takeUnlock();
    expect(lockNow().keyringCount).toBe(1);
  });

  it.each([
    [
      'unlockEncryptedNote',
      () => useAppStore.getState().unlockEncryptedNote(SECRET, 'hasło'),
    ],
    ['encryptNote', () => useAppStore.getState().encryptNote('NoteA.md', 'hasło')],
    [
      'encryptInlinePassage',
      () => useAppStore.getState().encryptInlinePassage({ pageId: SPAN_NOTE } as never),
    ],
    [
      'decryptInlinePassage',
      () => useAppStore.getState().decryptInlinePassage({ pageId: SPAN_NOTE } as never),
    ],
  ])('%s opens a key: "no keys" asked for before it is old (P2)', async (_name, open) => {
    const env = await startDrawingEnv();
    const answerLate = holdNext(env, 'lock.status');
    await run(() => useAppStore.getState().loadLockStatus());
    env.sim.keyring = 1;
    await run(open);
    expect(lockNow().keyringCount).toBe(1);
    await answerLate();
    expect(lockNow().keyringCount).toBe(1);
  });

  it('a question about the lock that fails is no answer: one asked for before it still counts (P3)', async () => {
    const env = await startDrawingEnv();
    env.sim.pinConfigured = false;
    await run(() => useAppStore.getState().loadLockStatus());
    env.sim.pinConfigured = true;
    const answerLate = holdNext(env, 'lock.status');
    await run(() => useAppStore.getState().loadLockStatus());
    env.failReads.add('lock.status');
    await run(() => useAppStore.getState().encryptNote('NoteA.md', 'hasło'));
    expect(lockNow().pinConfigured).toBe(false);
    await answerLate();
    expect(lockNow().pinConfigured).toBe(true);
  });

  it('a PIN set after a status asked for later counts (P2)', async () => {
    const env = await startDrawingEnv();
    env.sim.pinConfigured = false;
    await run(() => useAppStore.getState().loadLockStatus());
    const takePin = holdNext(env, 'lock.configure', 'later');
    await run(() => useAppStore.getState().configureAppLock({ newPassphrase: '1234' }));
    await run(() => useAppStore.getState().loadLockStatus());
    expect(lockNow().pinConfigured).toBe(false);
    await takePin();
    expect(lockNow().pinConfigured).toBe(true);
  });

  it('a change of the lock\'s settings opens nothing: a lock asked for before it and taken after it locks (P2)', async () => {
    const env = await startDrawingEnv();
    render(<MountedBoard />);
    await openBoardFor(SECRET);
    drawNewStroke(0);
    env.sim.nextActivity = 'lock';
    const takeLock = holdNext(env, 'lock.activity', 'later');
    await run(() => useAppStore.getState().reportLockActivity('tick'));
    await run(() => useAppStore.getState().configureAppLock({ newPassphrase: '1234' }));
    expect(lockNow().locked).toBe(false);
    await takeLock();
    expect(lockNow()).toMatchObject({ locked: true, keyringCount: 0 });
    expect(useAppStore.getState().activePage?.content).toBe('');
    expect(draftElementIds('/vault-1')).toEqual(new Set());
  });

  it('opening the same notebook again keeps its keys, so its secret drafts too (F1)', async () => {
    await startDrawingEnv();
    render(<MountedBoard />);
    await openBoardFor(SECRET);
    const stroke = drawNewStroke(0);
    await switchNotebook('/vault-1');
    expect(draftElementIds('/vault-1').has(stroke)).toBe(true);
    expect(useAppStore.getState().lockStatus.keyringCount).toBe(1);
  });

  it('a file read that answers after its board closed changes no other board, and none under a lock (F2)', async () => {
    const env = await startDrawingEnv();
    render(<MountedBoard />);
    await openFileBoard();
    const onFile = drawNewStroke(0);
    putBoardAside();
    env.disk.get('/vault-1')!.set(FILE, makeScene(FILE, [makeRect('z-innego-urządzenia')]));

    let answerRead = holdNext(env, 'drawing.read');
    await openFileBoard();
    expect(boardElementIds()).toEqual(new Set([onFile]));
    putBoardAside();
    await openBoardFor('NoteB.md');
    const onNote = drawNewStroke(20);
    const { drawingDraftId } = useAppStore.getState();
    await answerRead();
    expect(useAppStore.getState()).toMatchObject({ drawingDraftId, activeDrawingPath: null });
    expect(boardElementIds()).toEqual(new Set([onNote]));
    expect(draftElementIds('/vault-1')).toEqual(new Set([onFile, onNote]));
    putBoardAside();

    answerRead = holdNext(env, 'drawing.read');
    await openFileBoard();
    await run(() => useAppStore.getState().lockVault());
    await answerRead();
    expect(useAppStore.getState()).toMatchObject({
      drawingBoardOpen: false,
      drawingDraftId: null,
      activeDrawingPath: null,
    });
    // The unlock brings the board back, and only now does it see that the file changed.
    await run(() => useAppStore.getState().unlockVault('1234'));
    expect(boardElementIds()).toEqual(new Set(['z-innego-urządzenia']));
    expect(screen.getByTestId('drawing-stash-disk-changed')).toBeInTheDocument();
    expect(draftElementIds('/vault-1').has(onFile)).toBe(true);
  });

  it('a file that cannot be read is not a changed file: the draft stays on the board (F2)', async () => {
    const env = await startDrawingEnv();
    render(<MountedBoard />);
    await openFileBoard();
    const stroke = drawNewStroke(0);
    putBoardAside();
    env.failReads.add(FILE);
    await openFileBoard();
    expect(boardElementIds()).toEqual(new Set([stroke]));
    expect(screen.getByTestId('drawing-unsaved-badge')).toBeInTheDocument();
    expect(screen.queryByTestId('drawing-stash-disk-changed')).toBeNull();
  });

  it.each([
    ['picked in the library', 'drawing-load-svg-0', FILE],
    ['imported from Excalidraw', 'drawing-import-excalidraw-0', IMPORTED],
  ])('a drawing %s goes into the note the board was opened for, also from its chip (F3)', async (_how, chip, path) => {
    const env = await startDrawingEnv();
    render(<MountedBoard />);
    await openBoardFor('NoteA.md');
    fireEvent.click(screen.getByTestId(chip));
    await settle();
    expect(insertTick()).toBe(true);
    fireEvent.click(screen.getByTestId('drawing-save-btn'));
    await settle();
    expect(env.embeds).toEqual([`NoteA.md ← ${path}`]);

    // Drawn on and put aside, then back from the chip on another note's board.
    const stroke = drawNewStroke(0);
    putBoardAside();
    await openBoardFor('NoteB.md');
    fireEvent.click(screen.getByTestId('drawing-stash-restore'));
    await settle();
    expect(boardElementIds().has(stroke)).toBe(true);
    expect(screen.getByTestId('drawing-filename-input')).toHaveValue(path);
    expect(insertTick()).toBe(true);
    fireEvent.click(screen.getByTestId('drawing-save-btn'));
    await settle();
    expect(env.embeds).toEqual([`NoteA.md ← ${path}`, `NoteA.md ← ${path}`]);
  });

  it('the tick "Insert into note" stays as the user left it over a drawing of the library, a file changed elsewhere and a restore (F3)', async () => {
    const env = await startDrawingEnv();
    render(<MountedBoard />);
    await openBoardFor('NoteA.md');
    fireEvent.click(screen.getByTestId('drawing-insert-checkbox'));
    fireEvent.click(screen.getByTestId('drawing-load-svg-0'));
    await settle();
    expect(insertTick()).toBe(false);
    drawNewStroke(0);
    putBoardAside();

    // Opened by its file, from nowhere: the draft comes back whole, with its note and its tick.
    await openFileBoard();
    expect(insertTick()).toBe(false);
    fireEvent.click(screen.getByTestId('drawing-insert-checkbox'));
    putBoardAside();
    env.disk.get('/vault-1')!.set(FILE, makeScene(FILE, [makeRect('z-innego-urządzenia')]));
    await openFileBoard();
    expect(boardElementIds()).toEqual(new Set(['z-innego-urządzenia']));
    expect(insertTick()).toBe(true);
    fireEvent.click(screen.getByTestId('drawing-save-btn'));
    await settle();
    expect(env.embeds).toEqual([`NoteA.md ← ${FILE}`]);
  });

  it('a lock takes strokes that go into the secret note, not those of a file only opened from its board (F3)', async () => {
    await startDrawingEnv();
    render(<MountedBoard />);
    const drawOnFile = async (insert: boolean) => {
      await openBoardFor(SECRET);
      fireEvent.click(screen.getByTestId('drawing-load-svg-0'));
      await settle();
      expect(insertTick()).toBe(true);
      if (!insert) fireEvent.click(screen.getByTestId('drawing-insert-checkbox'));
      return drawNewStroke(0);
    };

    const onFile = await drawOnFile(false);
    await run(() => useAppStore.getState().lockVault());
    expect(draftElementIds('/vault-1')).toEqual(new Set([onFile]));
    await run(() => useAppStore.getState().unlockVault('1234'));
    await openBoardFor('NoteA.md');
    fireEvent.click(screen.getByTestId('drawing-stash-restore'));
    await settle();
    expect(boardElementIds()).toEqual(new Set([onFile]));
    expect(insertTick()).toBe(false);
    fireEvent.click(screen.getByTestId('drawing-close-btn'));
    fireEvent.click(screen.getByTestId('drawing-discard-btn'));

    const intoNote = await drawOnFile(true);
    expect(draftElementIds('/vault-1')).toEqual(new Set([intoNote]));
    await run(() => useAppStore.getState().lockEncryptedNote(SECRET));
    expect(draftElementIds('/vault-1')).toEqual(new Set());
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);
  });

  it.each([
    ['a new drawing', false],
    ['a file of the library', true],
  ])('unticking "Insert into note" does not take the secret off strokes drawn before: %s (P1)', async (_what, fromLibrary) => {
    await startDrawingEnv();
    render(<MountedBoard />);
    await openBoardFor(SECRET);
    if (fromLibrary) {
      fireEvent.click(screen.getByTestId('drawing-load-svg-0'));
      await settle();
    }
    const drawn = drawNewStroke(0);
    fireEvent.click(screen.getByTestId('drawing-insert-checkbox'));
    expect(insertTick()).toBe(false);
    // What is drawn beside them now is one work with them.
    const beside = drawNewStroke(30);
    expect(draftElementIds('/vault-1')).toEqual(new Set([drawn, beside]));
    await run(() => useAppStore.getState().lockVault());
    expect(draftElementIds('/vault-1')).toEqual(new Set());
  });

  it('strokes drawn for a secret note as an Excalidraw note go with its lock too, though the tick is off', async () => {
    const env = await startDrawingEnv();
    render(<MountedBoard />);
    const drawExcalidraw = async () => {
      await openBoardFor(SECRET);
      fireEvent.click(screen.getByTestId('drawing-format-excalidraw'));
      expect(insertTick()).toBe(false);
      return drawNewStroke(0);
    };

    // The time is over: out of reach until the note is unlocked.
    const stroke = await drawExcalidraw();
    await run(() => {
      env.expireKeys();
      env.tell({ type: 'encryption.locked', timeOver: true });
    });
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);
    expect(draftElementIds('/vault-1')).toEqual(new Set());
    await run(() => useAppStore.getState().unlockEncryptedNote(SECRET, 'hasło'));
    expect(boardElementIds()).toEqual(new Set([stroke]));

    // Locked by hand: gone, and no other board offers it.
    await run(() => useAppStore.getState().lockEncryptedNote(SECRET));
    expect(draftElementIds('/vault-1')).toEqual(new Set());
    await openBoardFor('NoteA.md');
    expect(screen.queryByTestId('drawing-stash-restore')).toBeNull();
    putBoardAside();

    // Ticked and unticked before anything is drawn: not for the note, as the user says.
    await openBoardFor(SECRET);
    fireEvent.click(screen.getByTestId('drawing-format-excalidraw'));
    fireEvent.click(screen.getByTestId('drawing-insert-checkbox'));
    fireEvent.click(screen.getByTestId('drawing-insert-checkbox'));
    const plain = drawNewStroke(0);
    await run(() => useAppStore.getState().lockEncryptedNote(SECRET));
    expect(draftElementIds('/vault-1')).toEqual(new Set([plain]));
  });

  it.each([
    ['loadPageEncryptionStatus', () => useAppStore.getState().loadPageEncryptionStatus(SPAN_NOTE)],
    ['refreshCoreData', () => useAppStore.getState().refreshCoreData()],
  ])(
    '%s: the answer that locks a passage and says that the keys are gone closes its saved board (F4)',
    async (_name, ask) => {
      const env = await startDrawingEnv();
      render(<MountedBoard />);
      await run(() => useAppStore.getState().openPage(SPAN_NOTE));
      await run(() =>
        useAppStore
          .getState()
          .decryptInlinePassage({ pageId: SPAN_NOTE, password: 'hasło' } as never),
      );
      act(() => {
        useAppStore.getState().openDrawingBoard({ insertIntoPageId: SPAN_NOTE });
      });
      await settle();
      drawNewStroke(0);
      fireEvent.click(screen.getByTestId('drawing-save-btn'));
      await settle();
      expect(screen.queryByTestId('drawing-unsaved-badge')).toBeNull();
      expect(useAppStore.getState().drawingBoardOpen).toBe(true);

      env.expireKeys();
      await run(ask);
      expect(useAppStore.getState().activePageEncryption?.inlineSpans[0]?.decryptedText).toBeUndefined();
      expect(useAppStore.getState().drawingBoardOpen).toBe(false);
    },
  );

  it('a chip opens its draft only where its note is still the one open (F5)', async () => {
    const env = await startDrawingEnv();
    render(<MountedBoard />);
    await openBoardFor('NoteB.md');
    const stroke = drawNewStroke(0);
    putBoardAside();
    /** Presses the chip of NoteB's draft on NoteA's board, NoteB's text still on its way. */
    const pressChip = async () => {
      await openBoardFor('NoteA.md');
      const answerPage = holdNext(env, 'page.read');
      fireEvent.click(screen.getByTestId('drawing-stash-restore'));
      await settle();
      expect(env.waiting).toBe(1);
      return answerPage;
    };
    const boardOpen = () => useAppStore.getState().drawingBoardOpen;

    let answerPage = await pressChip();
    await run(() => useAppStore.getState().lockVault());
    await answerPage();
    expect(boardOpen()).toBe(false);
    await run(() => useAppStore.getState().unlockVault('1234'));

    answerPage = await pressChip();
    await switchNotebook('/vault-2');
    await answerPage();
    expect(boardOpen()).toBe(false);
    await switchNotebook('/vault-1');

    answerPage = await pressChip();
    await run(() => useAppStore.getState().openPage('NoteA.md'));
    await answerPage();
    expect(boardOpen()).toBe(false);
    expect(useAppStore.getState().activePageId).toBe('NoteA.md');

    // Nothing in between: it opens. So it does when the note cannot be read (deleted meanwhile):
    // the chip is the only way to that work.
    answerPage = await pressChip();
    await answerPage();
    expect(boardElementIds()).toEqual(new Set([stroke]));
    env.failReads.add('NoteB.md');
    await (await pressChip())();
    expect(boardElementIds()).toEqual(new Set([stroke]));
  });

  it('random walk: a stroke disappears only after Discard, a Save that held it, or a lock of its unlocked note — in every notebook (S4)', async () => {
    function mulberry32(seed: number): () => number {
      let a = seed >>> 0;
      return () => {
        a = (a + 0x6d2b79f5) >>> 0;
        let t = Math.imul(a ^ (a >>> 15), 1 | a);
        t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
        return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
      };
    }

    /** `hidden`: out of reach while keys expired (`timeOver`); `free`: a lock may have taken it or not, the user cannot tell. */
    type StrokeState = 'kept' | 'hidden' | 'saved' | 'dropped' | 'free';
    interface Stroke {
      vault: string;
      /** The note its board was opened for, and whether the drawing goes into it. */
      note: string | null;
      ticked: boolean;
      /**
       * Drawn to go into the encrypted note, or with "Insert into note" ticked over it, or beside
       * such work not saved yet; unticking takes nothing back. `null`: beside work whose save has
       * answered while its board still shows it as unsaved.
       */
      secret: boolean | null;
      state: StrokeState;
    }

    const OPS = [
      'openNoteA',
      'openNoteB',
      'openSecret',
      'openFile',
      'openLoose',
      'openIpc',
      'holdRead',
      'holdPage',
      'holdLockStatus',
      'holdSave',
      'answer',
      'answer',
      'draw',
      'draw',
      'draw',
      'save',
      'closeWhileSaving',
      'tickInsert',
      'closeKeep',
      'closeDiscard',
      'overlay',
      'navigate',
      'lockApp',
      'autoLock',
      'lockNote',
      'lockAllNotes',
      'expireKeys',
      'switchNotebook',
      'openSameNotebook',
      'deleteOtherNotebook',
      'restoreChip',
      'loadFile',
    ] as const;

    vi.useFakeTimers({ toFake: ['Date'] });
    const seedCount = Number(process.env.RANDOM_WALK_SEEDS ?? 20);
    const seeds = [...new Set([...Array.from({ length: seedCount }, (_, i) => i + 1), 62])];
    for (const seed of seeds) {
      cleanup();
      vi.restoreAllMocks();
      useAppStore.getState().dispose();
      clearAllSessionDrafts();
      resetOverlayStackForTests();

      // What leaves (a lock, another notebook) waits for a save on its way, but not for long. A save
      // held here answers later than that: the wait is over at once.
      const settleWithin = draftFlush.settleWithin;
      vi.spyOn(draftFlush, 'settleWithin').mockImplementation((saves) => settleWithin(saves, 0));

      const rand = mulberry32(seed);
      const pick = <T,>(items: readonly T[]): T => items[Math.floor(rand() * items.length)]!;
      const env = await startDrawingEnv();
      env.sim.rememberKeys = seed % 2 === 0;
      const view = render(<MountedBoard />);
      const strokes = new Map<string, Stroke>();
      const trace: string[] = [];
      // The note the open board is for.
      let boardNote: string | null = null;

      const here = () => useAppStore.getState().vaultPath;
      const isOpen = () => useAppStore.getState().drawingBoardOpen;
      const isDirty = () => Boolean(screen.queryByTestId('drawing-unsaved-badge'));
      const drop = (match: (s: Stroke) => boolean) => {
        for (const s of strokes.values()) {
          if ((s.state === 'kept' || s.state === 'hidden') && match(s)) s.state = 'dropped';
        }
      };
      /** What a lock takes: every secret, or the notebook's `vault`. */
      const dropSecrets = (vault?: string) => {
        const inside = (s: Stroke) => vault === undefined || s.vault === vault;
        drop((s) => s.secret === true && inside(s));
        for (const s of strokes.values()) {
          if ((s.state === 'kept' || s.state === 'hidden') && s.secret === null && inside(s)) {
            s.state = 'free';
          }
        }
      };
      /** Expired keys hide secret drafts until their note is unlocked again (`lockSecretDrafts('hide')`). */
      const hideSecrets = () => {
        for (const s of strokes.values()) {
          if (s.state === 'kept' && s.secret === true) s.state = 'hidden';
          else if (s.state === 'kept' && s.secret === null) s.state = 'free';
        }
      };
      const showSecrets = (vault: string, pageId: string) => {
        for (const s of strokes.values()) {
          if (s.state === 'hidden' && s.vault === vault && s.note === pageId) s.state = 'kept';
        }
      };
      const dropOnScreen = () => {
        for (const id of boardElementIds()) {
          const s = strokes.get(id);
          if (s && s.state === 'kept') s.state = 'dropped';
        }
      };
      const answerDiscardQuestion = async () => {
        if (!screen.queryByTestId('drawing-discard-confirm')) return;
        if (rand() < 0.5) {
          fireEvent.click(screen.getByTestId('drawing-discard-keep'));
          return;
        }
        dropOnScreen();
        fireEvent.click(screen.getByTestId('drawing-discard-btn'));
        await settle();
      };
      const strokesOnBoard = () =>
        [...boardElementIds()].map((id) => strokes.get(id)).filter((s): s is Stroke => Boolean(s));
      const markSaved = () => {
        for (const [id, s] of strokes) {
          if (s.state === 'kept' && env.savedIds.has(id)) s.state = 'saved';
        }
      };
      const newStroke = () => {
        markSaved();
        const ticked = insertTick() === true;
        const beside = isDirty() ? strokesOnBoard() : [];
        const secret =
          (ticked && boardNote === SECRET) ||
          beside.some((s) => s.state === 'kept' && s.secret === true) ||
          (beside.some((s) => s.secret !== false) ? null : false);
        const id = drawNewStroke(Math.floor(rand() * 200));
        strokes.set(id, { vault: here(), note: boardNote, ticked, secret, state: 'kept' });
      };
      // A board that came back or changed by itself: work that comes back brings its note and its
      // tick; a board without any is for the note it says.
      const lookAtBoard = () => {
        if (!isOpen()) return;
        markSaved();
        const work = strokesOnBoard().find((s) => s.state === 'kept');
        if (!work) {
          boardNote = useAppStore.getState().drawingInsertTargetPageId;
          return;
        }
        boardNote = work.note;
        expect(
          insertTick(),
          `seed=${seed} (${trace.join(' → ')}): the tick of the work that came back`,
        ).toBe(work.note === null ? null : work.ticked);
      };
      const releases: Array<() => Promise<void>> = [];
      const answerAll = async () => {
        for (const release of releases.splice(0)) await release();
        lookAtBoard();
      };

      const check = () => {
        const where = `seed=${seed} (${trace.join(' → ')})`;
        const onBoard = boardElementIds();
        const drafts = new Map(VAULTS.map((v) => [v, draftElementIds(v)]));
        markSaved();
        // A clean board holds no unsaved secret: what is drawn on it next starts anew.
        if (isOpen() && !isDirty()) for (const s of strokesOnBoard()) s.secret = false;
        for (const [id, s] of strokes) {
          const findable =
            (onBoard.has(id) && here() === s.vault) || Boolean(drafts.get(s.vault as never)?.has(id));
          const elsewhere =
            (onBoard.has(id) && here() !== s.vault) ||
            VAULTS.some((v) => v !== s.vault && drafts.get(v)!.has(id));
          expect(elsewhere, `${where}: stroke ${id} of ${s.vault} shows in another notebook`).toBe(
            false,
          );
          if (s.state === 'kept') {
            expect(findable, `${where}: stroke ${id} (${s.vault}, for ${s.note}, secret=${s.secret}) was lost`).toBe(
              true,
            );
          } else if (s.state === 'hidden') {
            expect(findable, `${where}: hidden stroke ${id} (${s.vault}) is still visible`).toBe(false);
          } else if (s.state === 'dropped') {
            expect(findable, `${where}: dropped stroke ${id} (${s.vault}) is still there`).toBe(false);
          }
        }
      };

      for (let step = 0; step < 36; step++) {
        const op = pick(OPS);
        trace.push(op);
        // A step takes the user a second: new drawings are named by it.
        vi.setSystemTime(Date.now() + 1000);
        switch (op) {
          case 'openNoteA':
          case 'openNoteB':
          case 'openSecret': {
            const pageId = op === 'openNoteA' ? 'NoteA.md' : op === 'openNoteB' ? 'NoteB.md' : SECRET;
            await openBoardFor(pageId);
            if (pageId === SECRET) showSecrets(here(), SECRET);
            boardNote = pageId;
            lookAtBoard();
            break;
          }
          case 'openFile':
            act(() => {
              useAppStore.getState().openDrawingBoard({ path: FILE });
            });
            await settle();
            boardNote = null;
            lookAtBoard();
            break;
          case 'openLoose':
            await openBoardFor(null);
            boardNote = null;
            break;
          case 'openIpc':
            act(() => {
              executeUiPaletteAction('open-drawing', { fromIpc: true });
            });
            await settle();
            boardNote = useAppStore.getState().activePageId;
            break;
          case 'holdRead':
            releases.push(holdNext(env, 'drawing.read'));
            break;
          case 'holdPage':
            releases.push(holdNext(env, 'page.read'));
            break;
          case 'holdLockStatus':
            releases.push(holdNext(env, 'lock.status'));
            break;
          case 'holdSave':
            releases.push(holdNext(env, 'drawing.save'));
            break;
          case 'answer':
            await answerAll();
            break;
          case 'draw': {
            if (!isOpen()) {
              await openBoardFor('NoteA.md');
              boardNote = 'NoteA.md';
              lookAtBoard();
            }
            newStroke();
            break;
          }
          case 'save': {
            if (!isOpen() || !isDirty()) break;
            fireEvent.click(screen.getByTestId('drawing-save-btn'));
            await settle();
            break;
          }
          case 'closeWhileSaving': {
            if (!isOpen() || !isDirty()) break;
            releases.push(holdNext(env, 'drawing.save'));
            fireEvent.click(screen.getByTestId('drawing-save-btn'));
            newStroke();
            putBoardAside();
            break;
          }
          case 'tickInsert':
            if (!isOpen() || insertTick() === null) break;
            fireEvent.click(screen.getByTestId('drawing-insert-checkbox'));
            for (const s of strokesOnBoard()) {
              s.ticked = insertTick() === true;
              if (s.ticked && boardNote === SECRET) s.secret = true;
            }
            break;
          case 'closeKeep':
            if (!isOpen()) break;
            fireEvent.click(screen.getByTestId('drawing-close-btn'));
            if (screen.queryByTestId('drawing-discard-confirm')) {
              fireEvent.click(screen.getByTestId('drawing-discard-keep'));
              expect(isOpen()).toBe(true);
            }
            break;
          case 'closeDiscard': {
            if (!isOpen()) break;
            const dirty = isDirty();
            fireEvent.click(screen.getByTestId('drawing-close-btn'));
            if (screen.queryByTestId('drawing-discard-confirm')) {
              dropOnScreen();
              fireEvent.click(screen.getByTestId('drawing-discard-btn'));
              expect(isOpen()).toBe(false);
            } else if (isOpen()) {
              // Only a save on its way keeps a board open without a question.
              expect(env.waiting).toBeGreaterThan(0);
            } else {
              expect(dirty).toBe(false);
            }
            break;
          }
          case 'overlay':
            putBoardAside();
            break;
          case 'navigate':
            await run(() => useAppStore.getState().navigate({ destination: 'calendar' }));
            break;
          case 'lockApp':
          case 'autoLock':
            if (op === 'lockApp') {
              await run(() => useAppStore.getState().lockVault());
            } else {
              env.sim.nextActivity = 'lock';
              await run(() => useAppStore.getState().reportLockActivity('tick'));
            }
            dropSecrets();
            if (rand() < 0.5) await answerAll();
            expect(isOpen(), `seed=${seed} (${trace.join(' → ')}): a board over the lock`).toBe(false);
            check();
            await run(() => useAppStore.getState().unlockVault('1234'));
            if (useAppStore.getState().lockStatus.locked) await answerAll();
            lookAtBoard();
            break;
          case 'lockNote': {
            const vault = here();
            await run(() => useAppStore.getState().lockEncryptedNote(SECRET));
            dropSecrets(vault);
            break;
          }
          case 'lockAllNotes':
            await act(async () => {
              executeUiPaletteAction('lock-all-notes', { fromIpc: true });
            });
            await settle();
            dropSecrets();
            break;
          case 'expireKeys': {
            const hadKeys = env.sim.keyring > 0;
            env.sim.nextActivity = 'expire';
            await run(() => useAppStore.getState().reportLockActivity('tick'));
            if (hadKeys) hideSecrets();
            break;
          }
          case 'switchNotebook':
            await switchNotebook(here() === '/vault-1' ? '/vault-2' : '/vault-1');
            // Opening another notebook forgets every key: the user is asked about what goes with them.
            if (useUnsavedSources.getState().asked) {
              const leaves = rand() < 0.5;
              await run(() => useUnsavedSources.getState().answer(leaves));
              if (!leaves) break;
            }
            dropSecrets();
            break;
          case 'openSameNotebook':
            // Nothing is locked by that: nothing may go.
            await switchNotebook(here());
            break;
          case 'deleteOtherNotebook': {
            const other = here() === '/vault-1' ? '/vault-2' : '/vault-1';
            await run(() => useAppStore.getState().deleteVault(other, true));
            drop((s) => s.vault === other);
            break;
          }
          case 'restoreChip': {
            if (!isOpen()) break;
            const chip = screen.queryByTestId('drawing-stash-restore');
            if (!chip) break;
            fireEvent.click(chip);
            await answerDiscardQuestion();
            await settle();
            lookAtBoard();
            break;
          }
          case 'loadFile': {
            if (!isOpen()) break;
            const chip = screen.queryByTestId('drawing-load-svg-0');
            if (!chip) break;
            if (rand() < 0.5) env.failReads.add(FILE);
            const ticked = insertTick();
            fireEvent.click(chip);
            await answerDiscardQuestion();
            await settle();
            env.failReads.clear();
            // The board keeps its note and its tick, whatever it shows now.
            expect(insertTick(), `seed=${seed} (${trace.join(' → ')}): the tick`).toBe(ticked);
            break;
          }
        }
        check();
      }
      trace.push('answer');
      await answerAll();
      check();
      view.unmount();
    }
    // 20 walks take about 10 s here; a CI runner is slower than the 20 s a test has.
  }, 90_000);
});
