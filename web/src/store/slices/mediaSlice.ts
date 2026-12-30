import { translate } from '@/i18n';
import {
  type AttachmentsListResult,
  type CanvasDocument,
  diagLogEvent,
  normalizeRpcError,
  RpcCallError,
} from '@/rpc';
import {
  allocateDrawingDraftId,
  canvasDraftKey,
  findDrawingDraftFor,
  getCanvasDraft,
  getDrawingDraft,
} from '@/shell/sessionDrafts';
import { isSameBoard } from '@/views/canvasHistory';
import {
  attachmentsLoadGuard,
  canvasFollowGuard,
  canvasLoadGuard,
  canvasSaveGuard,
  CLOSED_DRAWING_BOARD,
  readCanvas,
  rt,
} from './shared';
import type { AppState, SliceCreator } from './types';
import { followNotebook } from './vaultHelpers';

export const createMediaSlice: SliceCreator<Pick<
  AppState,
  'playGlobalMedia' | 'setMediaFullscreenOpen' | 'updateGlobalMediaTranscript' | 'closeGlobalMedia' | 'startDictation' | 'stopDictation' | 'loadCanvas' | 'saveCanvas' | 'followCanvas' | 'loadAttachments' | 'loadPageQr' | 'encodeQrText' | 'receiveQrText' | 'clearPageQr' | 'loadDrawings' | 'readDrawing' | 'saveDrawing' | 'importExcalidraw' | 'openDrawingBoard' | 'closeDrawingBoard' | 'openScanView' | 'closeScanView'
>> = (set, get) => ({
  playGlobalMedia: (track) => set({ mediaPlayer: track }),

  setMediaFullscreenOpen: (open) =>
      set((s) => ({
        mediaPlayer: s.mediaPlayer ? { ...s.mediaPlayer, fullscreenOpen: open } : null,
      })),

  updateGlobalMediaTranscript: (path, segments) =>
      set((s) => ({
        mediaPlayer:
          s.mediaPlayer && s.mediaPlayer.path === path
            ? { ...s.mediaPlayer, transcript: segments }
            : s.mediaPlayer,
      })),

  closeGlobalMedia: () => set({ mediaPlayer: null }),

  startDictation: (target = 'editor') => set({ dictationOpen: true, dictationTarget: target }),

  stopDictation: () => set({ dictationOpen: false }),

  loadCanvas: async (canvasId = 'canvas-main') => {
      const { client, vaultPath } = get();
      if (!client) return;
      const ticket = canvasLoadGuard.begin();
      const follows = canvasFollowGuard.watch();
      // An explicit board is on its way: `CanvasView`'s first-listed-board fallback waits for it.
      // A read of the synthetic `canvas-main` asks for no board in particular and lets it run.
      set({ canvasRequestedId: canvasId === 'canvas-main' ? null : canvasId });
      let isOver = () => {};
      rt.canvasReading = new Promise((resolve) => {
        isOver = resolve;
      });
      try {
        const doc = await readCanvas(client, canvasId);
        if (ticket.isCurrent()) {
          set({ activeCanvas: doc, canvasRequestedId: null });
          // A change was told meanwhile that this answer may not know of.
          if (!follows.isCurrent()) void get().followCanvas();
        }
      } catch (err) {
        const draft = getCanvasDraft(canvasDraftKey(vaultPath, canvasId));
        if (ticket.isCurrent()) set({ canvasRequestedId: null });
        if (!draft) throw err;
        // What could not be saved into the file is there all the same (`CanvasView` shows the draft).
        if (ticket.isCurrent()) set({ activeCanvas: { ...draft.base, id: canvasId } });
      } finally {
        isOver();
      }
    },

  saveCanvas: async (canvas, { base, vaultPath } = {}) => {
      const { client, language, vaultPath: notebook } = get();
      if (!client) return null;
      if (vaultPath !== undefined && vaultPath !== notebook) {
        throw new RpcCallError(translate(language, 'canvasReasonNotebook'), 'other_vault');
      }
      const isShown = () => {
        const { activeCanvas, vaultPath: openNotebook } = get();
        const keyOf = (id: string) => canvasDraftKey(notebook, id);
        return (
          openNotebook === notebook &&
          activeCanvas !== null &&
          keyOf(activeCanvas.id) === keyOf(canvas.id)
        );
      };
      const fromView = get().activeDestination === 'canvas' && isShown();
      const follows = canvasFollowGuard.watch();
      canvasSaveGuard.begin();
      const { canvas: saved } = await client.call('canvas.save', {
        canvas,
        vaultPath: notebook,
        ...(base ? { base } : {}),
        ...(fromView ? { fromView } : {}),
      });
      canvasSaveGuard.begin();
      // (Another board, or notebook, may be open by now, or this one by its other name.)
      if (isShown()) {
        set((state) => ({ activeCanvas: { ...saved, id: state.activeCanvas?.id ?? saved.id } }));
        // The board was read again meanwhile, after a change that this answer may not know of.
        if (!follows.isCurrent()) void get().followCanvas();
      } else if (fromView && get().vaultPath === notebook) {
        // Another board took its place, and may show it in a portal.
        followNotebook(get, notebook);
      }
      return saved;
    },

  followCanvas: async () => {
      const { client, activeCanvas, vaultPath } = get();
      // (Also where no board is open: `loadCanvas` may be reading one.)
      const ticket = canvasFollowGuard.begin();
      if (!client || !activeCanvas) return;
      const shown = canvasLoadGuard.watch();
      let board: CanvasDocument;
      try {
        board = await readCanvas(client, activeCanvas.id);
      } catch (err) {
        // It stays as it was read last. A save that meets the damaged file says so.
        void diagLogEvent(
          'app',
          'warning',
          `the open canvas could not be read again: ${normalizeRpcError(err).message}`,
        );
        return;
      }
      if (!shown.isCurrent() || !ticket.isCurrent() || get().vaultPath !== vaultPath) return;
      // (Another board, asked for before this one was read again, may have taken its place.)
      set(({ activeCanvas: open }) =>
        open?.id === activeCanvas.id && !isSameBoard(open, board) ? { activeCanvas: board } : {},
      );
    },

  loadAttachments: async (kind, query) => {
      const { client, vaultPath: expectedVaultPath, attachmentsKind, attachmentsQuery } = get();
      if (!client) return;
      const nextKind = kind ?? attachmentsKind;
      const nextQuery = query ?? attachmentsQuery;
      set({ attachmentsKind: nextKind, attachmentsQuery: nextQuery });
      const ticket = attachmentsLoadGuard.begin();
      // An answer (or a failure) that finds a newer request in charge, or another notebook open, is
      // dropped: the list shown is always that of the filter and the query in the state.
      const current = () =>
        ticket.isCurrent() && get().vaultPath === expectedVaultPath;
      let res: AttachmentsListResult;
      try {
        res = await client.call('attachments.list', { kind: nextKind, query: nextQuery });
      } catch (err) {
        if (!current()) return;
        set({ attachmentsHydrated: true });
        throw err;
      }
      if (!current()) return;
      set({
        attachments: res.items,
        attachmentsTotalBytes: res.totalBytes,
        attachmentsHydrated: true,
      });
    },

  loadPageQr: async (pageId, options) => {
      const { client } = get();
      if (!client) return;
      const res = await client.call('page.qr', {
        pageId,
        ...(options?.blockIndex !== undefined ? { blockIndex: options.blockIndex } : {}),
        ...(options?.format ? { format: options.format } : {}),
      });
      set({ pageQr: res });
    },

  encodeQrText: async (title, text) => {
      const { client } = get();
      if (!client) return null;
      return client.call('qr.encode', { title, text });
    },

  receiveQrText: async (params) => {
      const { client } = get();
      if (!client) return null;
      const res = await client.call('qr.receive', params);
      await get().refreshCoreData();
      return res;
    },

  clearPageQr: () => set({ pageQr: null }),

  loadDrawings: async () => {
      const { client } = get();
      if (!client) return;
      try {
        const res = await client.call('drawing.list', {});
        set({ drawingsList: res.drawings });
      } catch {
        set({ drawingsList: [] });
      }
    },

  readDrawing: async (path) => {
      const { client } = get();
      if (!client) return null;
      try {
        return await client.call('drawing.read', { path });
      } catch (err) {
        const error = normalizeRpcError(err);
        if (error.code === 'not_found') return null;
        throw error;
      }
    },

  saveDrawing: async (params) => {
      const { client, language } = get();
      if (!client) return null;
      const res = await client.call('drawing.save', params);
      // Saved, whatever comes of the lists: the board waits for the save alone.
      Promise.all([get().loadDrawings(), get().refreshCoreData()]).catch((err: unknown) => {
        const reason = normalizeRpcError(err).message;
        void diagLogEvent('app', 'warning', `the notebook was not read after a drawing was saved: ${reason}`);
      });
      get().pushToast({
        id: `drawing-save-${Date.now()}`,
        ...(res.insertError
          ? {
              message: translate(language, 'drawingNotInsertedToast', { error: res.insertError }),
              tone: 'warning',
            }
          : {
              message: translate(language, 'drawingSavedToast', { path: res.path }),
              tone: 'success',
            }),
      });
      return res;
    },

  importExcalidraw: async (sourcePath, targetName) => {
      const { client, language } = get();
      if (!client) return null;
      const res = await client.call('drawing.importExcalidraw', {
        sourcePath,
        ...(targetName ? { targetName } : {}),
      });
      await get().loadDrawings();
      get().pushToast({
        id: `drawing-import-${Date.now()}`,
        message: translate(language, 'drawingImportedToast', { path: res.path }),
        tone: 'success',
      });
      return res;
    },

  openDrawingBoard: (options) => {
      rt.suspendedDrawingBoard = null;
      set((s) => {
        const path = options?.path ?? null;
        const pageId =
          options && 'insertIntoPageId' in options
            ? (options.insertIntoPageId ?? null)
            : path
              ? null
              : s.activePageId;
        const named = options?.draftId ? getDrawingDraft(options.draftId) : null;
        // An id without a draft is a board that was clean when it was hidden (the unlock).
        const cleanId = options?.draftId && !named ? options.draftId : null;
        // A draft comes back whole, with its own file and note, whether it is named or found by
        // what the board is opened for; one of another notebook is not opened.
        const draft =
          named?.vaultPath === s.vaultPath
            ? named
            : cleanId || options?.fresh
              ? null
              : findDrawingDraftFor(s.vaultPath, path, pageId);
        return {
          drawingBoardOpen: true,
          drawingDraftId: draft?.draftId ?? cleanId ?? allocateDrawingDraftId(),
          activeDrawingPath: draft ? draft.activeDrawingPath : path,
          drawingInsertTargetPageId: draft ? draft.insertTargetPageId : pageId,
          paletteOpen: false,
          switcherOpen: false,
          shortcutsOpen: false,
          componentGalleryOpen: false,
          conflictModalOpen: false,
          vaultSwitcherOpen: false,
          globalReplaceOpen: false,
          notificationsOpen: false,
          maintenanceModalOpen: false,
          templatePickerOpen: false,
          appLockModalOpen: false,
          themePagesModalOpen: false,
        };
      });
      void get().loadDrawings();
    },

  closeDrawingBoard: () => {
      rt.suspendedDrawingBoard = null;
      set(CLOSED_DRAWING_BOARD);
    },

  openScanView: (options) =>
      set((s) => ({
        scanViewOpen: true,
        scanInsertTargetPageId: options?.insertIntoPageId ?? s.activePageId,
        paletteOpen: false,
        switcherOpen: false,
        shortcutsOpen: false,
        componentGalleryOpen: false,
      })),

  closeScanView: () =>
      set({
        scanViewOpen: false,
        scanInsertTargetPageId: null,
      }),
});
