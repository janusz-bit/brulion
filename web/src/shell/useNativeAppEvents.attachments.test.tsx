import { act, cleanup, render, screen, waitFor } from '@testing-library/react';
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

describe('app open <attachment> opens attachments in their viewer, never as editable page text', () => {
  let pageReadCalls: string[];

  beforeEach(async () => {
    window.localStorage.clear();
    useAppStore.getState().dispose();
    forgetHandledDeepLinks();
    forgetHandledIpcActions();
    ipcListeners.onAction = null;
    pageReadCalls = [];

    const base = createMockTransport({ language: 'pl' });
    const transport: RpcTransport = {
      kind: base.kind,
      subscribe: (listener) => base.subscribe(listener),
      async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        if (method === 'page.read') {
          pageReadCalls.push((params as RpcParams<'page.read'>).pageId);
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

  it('opens a PDF from IPC "open" in the PDF viewer and never reads it as a page', async () => {
    render(<NativeEventsHost />);
    await waitFor(() => expect(ipcListeners.onAction).not.toBeNull());

    await act(async () => {
      ipcListeners.onAction!({
        action: 'open',
        id: 'zasoby/Wykład żółwia.pdf',
        path: 'zasoby/Wykład żółwia.pdf',
        target: { destination: 'pdf', filePath: 'zasoby/Wykład żółwia.pdf' },
      });
    });

    await waitFor(() => {
      const s = useAppStore.getState();
      expect(s.activeDestination).toBe('pdf');
      const activeTab = s.tabs.find((tb) => tb.id === s.activeTabId);
      expect(activeTab?.target.filePath).toBe('zasoby/Wykład żółwia.pdf');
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
        target: { destination: 'page', pageId: 'zasoby/raport.pdf' },
      });
    });

    await waitFor(() => {
      expect(useAppStore.getState().activeDestination).toBe('pdf');
    });
    expect(useAppStore.getState().splitPageId).toBeNull();
    expect(pageReadCalls).toEqual([]);
  });

  it('opens a drawing (.svg / .excalidraw) in the drawing board instead of PageView', async () => {
    render(<NativeEventsHost />);
    await waitFor(() => expect(ipcListeners.onAction).not.toBeNull());

    await act(async () => {
      ipcListeners.onAction!({
        action: 'open',
        id: 'zasoby/schemat.svg',
        path: 'zasoby/schemat.svg',
      });
    });

    await waitFor(() => {
      const s = useAppStore.getState();
      expect(s.drawingBoardOpen).toBe(true);
      expect(s.activeDrawingPath).toBe('zasoby/schemat.svg');
    });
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
      });
    });

    await waitFor(() => {
      expect(useAppStore.getState().activeDestination).toBe('attachments');
      expect(screen.getByTestId('attachment-preview-drawer')).toBeInTheDocument();
    });
    expect(pageReadCalls).toEqual([]);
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
