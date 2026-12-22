import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type IpcActionPayload,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { AttachmentsView } from '@/views/AttachmentsView';
import {
  dispatchBrulionDeepLinkUrl,
  forgetHandledDeepLinks,
  forgetHandledIpcActions,
  useNativeAppEvents,
} from './useNativeAppEvents';

const ipcListeners = vi.hoisted(() => ({
  onAction: null as ((payload: IpcActionPayload) => void) | null,
}));

vi.mock('@/rpc', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/rpc')>();
  return {
    ...actual,
    isTauriRuntime: () => true,
    isDesktopTauri: () => true,
    desktopTakePendingDeepLinks: async () => [],
    ipcTakePendingActions: async () => [],
    subscribeDeepLink: () => () => {},
    subscribeTrayAction: () => () => {},
    subscribeIpcUiRequest: () => () => {},
    subscribeIpcAction: (handler: (payload: IpcActionPayload) => void) => {
      ipcListeners.onAction = handler;
      return () => {
        if (ipcListeners.onAction === handler) ipcListeners.onAction = null;
      };
    },
  };
});

function NativeEventsHost() {
  const ready = useAppStore((s) => s.ready);
  useNativeAppEvents(ready, 'linux');
  return null;
}

describe('app open <attachment> and encrypted notes route to the right viewer', () => {
  let pageReadCalls: string[];
  let readableDrawings: Set<string>;

  beforeEach(async () => {
    window.localStorage.clear();
    useAppStore.getState().dispose();
    forgetHandledDeepLinks();
    forgetHandledIpcActions();
    ipcListeners.onAction = null;
    pageReadCalls = [];
    readableDrawings = new Set(['assets/schemat.svg', 'zasoby/tablica.excalidraw']);

    const base = createMockTransport({ language: 'pl' });
    const transport: RpcTransport = {
      kind: base.kind,
      subscribe: (listener) => base.subscribe(listener),
      async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        if (method === 'page.read') {
          const pageId = (params as RpcParams<'page.read'>).pageId;
          pageReadCalls.push(pageId);
          if (/\.(?:mdenc|encrypted)$/i.test(pageId)) {
            return {
              id: pageId,
              title: pageId.replace(/\.(?:mdenc|encrypted)$/i, ''),
              folderId: 'folder-root',
              folderName: 'Strony',
              content: '',
              blocks: [],
              tags: [],
              updatedAt: '2026-12-22 10:00',
              encrypted: true,
            } as unknown as RpcResult<M>;
          }
        }
        if (method === 'drawing.read') {
          const path = (params as RpcParams<'drawing.read'>).path;
          if (!readableDrawings.has(path)) {
            throw new Error(`Not a Brulion drawing: ${path}`);
          }
          return {
            path,
            format: path.endsWith('.excalidraw') ? 'excalidraw' : 'svg',
            paper: 'plain',
            theme: 'dark',
            strokes: [],
          } as unknown as RpcResult<M>;
        }
        return base.call(method, params);
      },
    };
    const client = new BrulionClient(transport);
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
      await useAppStore.getState().navigate({ destination: 'journal' });
    });
    pageReadCalls = [];
  });

  afterEach(() => {
    cleanup();
    useAppStore.getState().dispose();
    forgetHandledDeepLinks();
    forgetHandledIpcActions();
    window.localStorage.clear();
  });

  it('keeps encrypted notes (.mdenc and .encrypted) as pages across openPage, navigate, split pane, and IPC open', async () => {
    render(<NativeEventsHost />);
    await waitFor(() => expect(ipcListeners.onAction).not.toBeNull());

    await act(async () => {
      await useAppStore.getState().openPage('Sejf.mdenc');
    });
    expect(useAppStore.getState().activeDestination).toBe('page');
    expect(useAppStore.getState().activePageId).toBe('Sejf.mdenc');
    expect(pageReadCalls).toContain('Sejf.mdenc');

    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'page', pageId: 'Tajne.encrypted' });
    });
    expect(useAppStore.getState().activeDestination).toBe('page');
    expect(useAppStore.getState().activePageId).toBe('Tajne.encrypted');

    await act(async () => {
      await useAppStore.getState().openInSplitPane('Sejf.mdenc');
    });
    expect(useAppStore.getState().splitPageId).toBe('Sejf.mdenc');

    await act(async () => {
      ipcListeners.onAction!({
        action: 'open',
        id: 'Sejf.mdenc',
        path: 'Sejf.mdenc',
        target: { destination: 'page', pageId: 'Sejf.mdenc' },
      });
    });
    await waitFor(() => {
      expect(useAppStore.getState().activeDestination).toBe('page');
      expect(useAppStore.getState().activePageId).toBe('Sejf.mdenc');
    });
  });

  it('opens a PDF from the real IPC payload in the PDF viewer, preserving #page=3, and never reads it as a page', async () => {
    render(<NativeEventsHost />);
    await waitFor(() => expect(ipcListeners.onAction).not.toBeNull());

    await act(async () => {
      ipcListeners.onAction!({
        action: 'open',
        id: 'zasoby/Wykład żółwia.pdf',
        path: 'zasoby/Wykład żółwia.pdf',
        target: {
          destination: 'pdf',
          pageId: 'zasoby/Wykład żółwia.pdf',
          heading: 'page=3',
        },
      });
    });

    await waitFor(() => {
      const s = useAppStore.getState();
      expect(s.activeDestination).toBe('pdf');
      const activeTab = s.tabs.find((tb) => tb.id === s.activeTabId);
      expect(activeTab?.target.filePath).toBe('zasoby/Wykład żółwia.pdf#page=3');
    });
    expect(pageReadCalls).toEqual([]);
  });

  it('routes IPC "open" with side:true for a PDF to the PDF viewer instead of split-pane page.read', async () => {
    render(<NativeEventsHost />);
    await waitFor(() => expect(ipcListeners.onAction).not.toBeNull());

    await act(async () => {
      ipcListeners.onAction!({
        action: 'open',
        id: 'zasoby/raport.pdf',
        path: 'zasoby/raport.pdf',
        side: true,
        target: { destination: 'pdf', pageId: 'zasoby/raport.pdf' },
      });
    });

    await waitFor(() => {
      expect(useAppStore.getState().activeDestination).toBe('pdf');
    });
    expect(useAppStore.getState().splitPageId).toBeNull();
    expect(pageReadCalls).toEqual([]);
  });

  it('opens a drawing SVG in the drawing board with NO insert target, and sends a plain SVG picture to Attachments', async () => {
    // Open a regular note first so activePageId is non-null.
    const firstPage = useAppStore.getState().tree!.folders.flatMap((f) => f.pages)[0]!;
    await act(async () => {
      await useAppStore.getState().openPage(firstPage.id);
    });
    expect(useAppStore.getState().activePageId).toBe(firstPage.id);
    pageReadCalls = [];

    // 1. Readable drawing SVG opened directly via openPage -> drawing board with null insert target.
    await act(async () => {
      await useAppStore.getState().openPage('assets/schemat.svg');
    });
    expect(useAppStore.getState().drawingBoardOpen).toBe(true);
    expect(useAppStore.getState().activeDrawingPath).toBe('assets/schemat.svg');
    expect(useAppStore.getState().drawingInsertTargetPageId).toBeNull();
    expect(pageReadCalls).toEqual([]);

    act(() => useAppStore.getState().closeDrawingBoard());

    // 2. Plain SVG picture (no Excalidraw scene) -> Attachments, NEVER drawing board.
    await act(async () => {
      await useAppStore.getState().openPage('assets/logo.svg');
    });
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);
    expect(useAppStore.getState().activeDestination).toBe('attachments');
    expect(pageReadCalls).toEqual([]);
  });

  it('routes non-note files like dane.geojson and kopia.7z by resolved IPC destination to Attachments', async () => {
    render(<NativeEventsHost />);
    await waitFor(() => expect(ipcListeners.onAction).not.toBeNull());

    for (const file of ['zasoby/dane.geojson', 'zasoby/kopia.7z']) {
      await act(async () => {
        ipcListeners.onAction!({
          action: 'open',
          id: file,
          path: file,
          target: { destination: 'attachments', pageId: file },
        });
      });

      await waitFor(() => {
        expect(useAppStore.getState().activeDestination).toBe('attachments');
        expect(useAppStore.getState().activeFilePath).toBe(file);
      });
    }
    expect(pageReadCalls).toEqual([]);
  });

  it('opens a raster image (.png) attachment in Attachments with its preview drawer open', async () => {
    const pngItem = {
      id: 'att-zolw-png',
      path: 'zasoby/żółw.png',
      name: 'żółw.png',
      kind: 'image' as const,
      sizeBytes: 4096,
      updatedAt: '2026-12-22 10:00',
      referencedBy: [],
    };
    const origClient = useAppStore.getState().client!;
    vi.spyOn(origClient, 'call').mockImplementation(async (method, params) => {
      if (method === 'attachments.list') {
        return { items: [pngItem], totalBytes: pngItem.sizeBytes } as never;
      }
      if (method === 'page.read') {
        pageReadCalls.push((params as RpcParams<'page.read'>).pageId);
      }
      return BrulionClient.prototype.call.call(origClient, method, params);
    });
    await act(async () => {
      await useAppStore.getState().loadAttachments();
    });

    render(
      <>
        <NativeEventsHost />
        <AttachmentsView />
      </>,
    );
    await waitFor(() => expect(ipcListeners.onAction).not.toBeNull());

    await act(async () => {
      ipcListeners.onAction!({
        action: 'open',
        id: pngItem.path,
        path: pngItem.path,
        target: { destination: 'attachments', pageId: pngItem.path },
      });
    });

    await waitFor(() => {
      expect(useAppStore.getState().activeDestination).toBe('attachments');
      expect(screen.getByTestId('attachment-preview-drawer')).toBeInTheDocument();
    });
    expect(pageReadCalls).toEqual([]);
  });

  it('drops an earlier filter/query for a requested file, reopens on repeat request, and reports a missing file', async () => {
    const pngItem = {
      id: 'att-zolw-png',
      path: 'zasoby/żółw.png',
      name: 'żółw.png',
      kind: 'image' as const,
      sizeBytes: 4096,
      updatedAt: '2026-12-22 10:00',
      referencedBy: [],
    };
    const origClient = useAppStore.getState().client!;
    vi.spyOn(origClient, 'call').mockImplementation(async (method, params) => {
      if (method === 'attachments.list') {
        const p = params as RpcParams<'attachments.list'>;
        const kind = p.kind ?? 'all';
        const q = (p.query ?? '').trim().toLowerCase();
        const items = [pngItem].filter(
          (item) =>
            (kind === 'all' || item.kind === kind) &&
            (!q || item.name.toLowerCase().includes(q) || item.path.toLowerCase().includes(q)),
        );
        return {
          items,
          totalBytes: items.reduce((sum, item) => sum + item.sizeBytes, 0),
        } as never;
      }
      return BrulionClient.prototype.call.call(origClient, method, params);
    });

    // Simulate an earlier visit with a restrictive filter and search query.
    await act(async () => {
      await useAppStore.getState().loadAttachments('pdf', 'czego-nie-ma');
    });
    expect(useAppStore.getState().attachments).toEqual([]);

    render(
      <>
        <NativeEventsHost />
        <AttachmentsView />
      </>,
    );
    await waitFor(() => expect(ipcListeners.onAction).not.toBeNull());

    // 1. Opening the PNG drops the stale filter/query and opens the preview drawer.
    await act(async () => {
      ipcListeners.onAction!({
        action: 'open',
        id: pngItem.path,
        path: pngItem.path,
        target: { destination: 'attachments', pageId: pngItem.path },
      });
    });

    const drawer = await screen.findByTestId('attachment-preview-drawer');
    expect(useAppStore.getState().attachmentsKind).toBe('all');
    expect(useAppStore.getState().attachmentsQuery).toBe('');

    // 2. Closing the drawer and sending the exact same `app open` again reopens it.
    fireEvent.click(within(drawer).getByRole('button', { name: 'Zamknij' }));
    await waitFor(() => {
      expect(screen.queryByTestId('attachment-preview-drawer')).toBeNull();
    });

    await act(async () => {
      ipcListeners.onAction!({
        action: 'open',
        id: pngItem.path,
        path: pngItem.path,
        target: { destination: 'attachments', pageId: pngItem.path },
      });
    });

    await screen.findByTestId('attachment-preview-drawer');

    // 3. Requesting a missing attachment reports an error instead of staying silent.
    await act(async () => {
      ipcListeners.onAction!({
        action: 'open',
        id: 'zasoby/brak-pliku.png',
        path: 'zasoby/brak-pliku.png',
        target: { destination: 'attachments', pageId: 'zasoby/brak-pliku.png' },
      });
    });

    const alert = await screen.findByTestId('attachments-missing-file');
    expect(alert).toHaveAttribute('role', 'alert');
    expect(alert).toHaveTextContent('zasoby/brak-pliku.png');
    expect(screen.queryByTestId('attachment-preview-drawer')).toBeNull();
  });

  it('routes brulion://open for a PDF directly to the PDF viewer', async () => {
    const handled = dispatchBrulionDeepLinkUrl(
      `brulion://open?path=${encodeURIComponent('zasoby/Wykład żółwia.pdf#page=2')}`,
    );
    expect(handled).toBe(true);

    await waitFor(() => {
      const s = useAppStore.getState();
      expect(s.activeDestination).toBe('pdf');
      const activeTab = s.tabs.find((tb) => tb.id === s.activeTabId);
      expect(activeTab?.target.filePath).toBe('zasoby/Wykład żółwia.pdf#page=2');
    });
    expect(pageReadCalls).toEqual([]);
  });
});
