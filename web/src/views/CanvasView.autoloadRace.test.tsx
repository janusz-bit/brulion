import { act, cleanup, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type CanvasDocument,
  type CanvasListResult,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { CanvasView } from './CanvasView';

// `CanvasView` asks for `canvas.list` as soon as it mounts and, while the store holds no board
// (or only the empty synthetic `canvas-main`), opens the first listed board. A board the user
// opened explicitly is read at the same time; whichever IPC answer comes first, the list's
// fallback must never replace the board that was asked for.

const ZOLW = 'Plany/Żółw.canvas';
const PROJEKT = 'Projekt — ąćęłńóśźż.canvas';

function board(id: string, title: string, text: string): CanvasDocument {
  return {
    id,
    title,
    nodes: [{ id: `${title}-1`, kind: 'text', x: 0, y: 0, width: 220, height: 90, text }],
    edges: [],
  };
}

const BOARDS: Record<string, CanvasDocument> = {
  [ZOLW]: board(ZOLW, 'Żółw', 'Skorupa żółwia'),
  [PROJEKT]: board(PROJEKT, 'Projekt', 'Zażółć gęślą jaźń'),
};

const EMPTY_MAIN: CanvasDocument = { id: 'canvas-main', title: 'Tablica', nodes: [], edges: [] };

interface Deferred<T> {
  resolve: (value: T) => void;
  reject: (err: unknown) => void;
}

/** A notebook whose `canvas.list` and `canvas.read` answers the test hands over one by one. */
function raceClient() {
  const base = createMockTransport();
  const reads: Array<{ canvasId: string } & Deferred<CanvasDocument>> = [];
  const lists: Array<Deferred<CanvasListResult>> = [];
  const transport: RpcTransport = {
    kind: base.kind,
    call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      if (method === 'canvas.list') {
        return new Promise<CanvasListResult>((resolve, reject) => {
          lists.push({ resolve, reject });
        }) as Promise<RpcResult<M>>;
      }
      if (method === 'canvas.read') {
        const canvasId = (params as RpcParams<'canvas.read'>).canvasId;
        return new Promise<CanvasDocument>((resolve, reject) => {
          reads.push({ canvasId, resolve, reject });
        }) as Promise<RpcResult<M>>;
      }
      return base.call(method, params);
    },
    subscribe: (listener) => base.subscribe(listener),
  };
  const client = new BrulionClient(transport);

  const flush = async () => {
    await act(async () => {
      for (let i = 0; i < 5; i += 1) await new Promise((r) => setTimeout(r, 0));
    });
  };

  return {
    client,
    reads,
    readIds: () => reads.map((r) => r.canvasId),
    async answerList() {
      const pending = lists.splice(0);
      expect(pending.length).toBeGreaterThan(0);
      for (const l of pending) {
        l.resolve({
          canvases: [ZOLW, PROJEKT].map((id) => ({
            id,
            path: id,
            title: BOARDS[id]!.title,
            nodeCount: 1,
            edgeCount: 0,
            updatedAt: 'teraz',
          })),
        });
      }
      await flush();
    },
    async answerRead(canvasId: string) {
      const index = reads.findIndex((r) => r.canvasId === canvasId);
      expect(index).toBeGreaterThanOrEqual(0);
      const [read] = reads.splice(index, 1);
      read!.resolve(structuredClone(BOARDS[canvasId] ?? { ...EMPTY_MAIN, id: canvasId }));
      await flush();
    },
    async failRead(canvasId: string) {
      const index = reads.findIndex((r) => r.canvasId === canvasId);
      expect(index).toBeGreaterThanOrEqual(0);
      const [read] = reads.splice(index, 1);
      read!.reject(new Error(`Nie można odczytać ${canvasId}`));
      await flush();
    },
    pendingLists: () => lists.length,
    flush,
  };
}

function setup(activeCanvas: CanvasDocument | null) {
  const server = raceClient();
  useAppStore.setState({ client: server.client, language: 'pl', activeCanvas });
  return server;
}

afterEach(() => {
  cleanup();
  useAppStore.setState({ activeCanvas: null });
});

describe('CanvasView canvas.list auto-load vs an explicitly opened board', () => {
  for (const [label, start] of [
    ['no board loaded yet', null],
    ['the empty synthetic canvas-main', EMPTY_MAIN],
  ] as const) {
    it(`never opens the first listed board over an explicit open (${label})`, async () => {
      const server = setup(start);
      let failed: unknown = null;
      // Explicit open of a board, as navigation (link, switcher, tab, file tree) does it.
      const load = useAppStore
        .getState()
        .loadCanvas(PROJEKT)
        .catch((err: unknown) => {
          failed = err;
        });
      render(<CanvasView />);
      await server.flush();

      // `canvas.list` answers before the explicit `canvas.read`.
      await server.answerList();
      expect(server.readIds()).not.toContain(ZOLW);

      await server.answerRead(PROJEKT);
      await load;
      expect(failed).toBeNull();
      expect(useAppStore.getState().activeCanvas?.id).toBe(PROJEKT);
      const view = screen.getByTestId('canvas-view');
      expect(within(view).getByText('Zażółć gęślą jaźń')).toBeInTheDocument();
      expect(within(view).queryByText('Skorupa żółwia')).not.toBeInTheDocument();
      expect(server.readIds()).not.toContain(ZOLW);
    });
  }

  it('never opens the first listed board over a navigation to an explicit board', async () => {
    const server = setup(EMPTY_MAIN);
    render(<CanvasView />);
    await server.flush();
    await act(async () => {
      void useAppStore.getState().navigate({ destination: 'canvas', canvasId: PROJEKT });
      await Promise.resolve();
    });
    await server.flush();
    await server.answerList();
    expect(server.readIds()).not.toContain(ZOLW);
    await server.answerRead(PROJEKT);
    expect(useAppStore.getState().activeCanvas?.id).toBe(PROJEKT);
    expect(screen.getByText('Zażółć gęślą jaźń')).toBeInTheDocument();
  });

  it('still opens the first listed board when no board was asked for', async () => {
    const server = setup(EMPTY_MAIN);
    // The Canvas rail destination with no board: navigation reads `canvas-main`.
    const load = useAppStore.getState().loadCanvas();
    render(<CanvasView />);
    await server.flush();
    await server.answerRead('canvas-main');
    await load;
    await server.answerList();

    await waitFor(() => expect(server.readIds()).toContain(ZOLW));
    await server.answerRead(ZOLW);
    expect(useAppStore.getState().activeCanvas?.id).toBe(ZOLW);
    expect(screen.getByText('Skorupa żółwia')).toBeInTheDocument();
  });

  it('keeps the newer explicit board when switching boards while canvas.list runs again', async () => {
    const server = setup(EMPTY_MAIN);
    const first = useAppStore.getState().loadCanvas(PROJEKT);
    const { rerender } = render(<CanvasView key="first" />);
    await server.flush();
    await server.answerRead(PROJEKT);
    await first;
    await server.answerList();
    expect(useAppStore.getState().activeCanvas?.id).toBe(PROJEKT);

    // Switch explicitly to the other board; a re-run of `canvas.list` (after a save) races it.
    const second = useAppStore.getState().loadCanvas(ZOLW);
    // The worst case for the fallback: the store shows no listed board while B is on its way.
    await act(async () => {
      useAppStore.setState({ activeCanvas: { ...EMPTY_MAIN } });
    });
    rerender(<CanvasView key="second" />);
    await server.flush();
    expect(server.pendingLists()).toBe(1);
    await server.answerList();
    expect(server.readIds()).toEqual([ZOLW]);
    await server.answerRead(ZOLW);
    await second;
    expect(useAppStore.getState().activeCanvas?.id).toBe(ZOLW);
    expect(screen.getByText('Skorupa żółwia')).toBeInTheDocument();
  });

  it('keeps an explicit open from A to B: B wins over A and over the list fallback', async () => {
    const server = setup(null);
    const a = useAppStore.getState().loadCanvas(ZOLW);
    const b = useAppStore.getState().loadCanvas(PROJEKT);
    render(<CanvasView />);
    await server.flush();
    await server.answerList();
    await server.answerRead(PROJEKT);
    await server.answerRead(ZOLW);
    await Promise.all([a, b]);
    expect(useAppStore.getState().activeCanvas?.id).toBe(PROJEKT);
    expect(useAppStore.getState().canvasRequestedId).toBeNull();
    expect(screen.getByText('Zażółć gęślą jaźń')).toBeInTheDocument();
  });

  it('clears the pending explicit board when its read fails', async () => {
    const server = setup(EMPTY_MAIN);
    const failure = useAppStore
      .getState()
      .loadCanvas(PROJEKT)
      .then(
        () => null,
        (err: unknown) => err,
      );
    expect(useAppStore.getState().canvasRequestedId).toBe(PROJEKT);
    await server.failRead(PROJEKT);
    expect(String(await failure)).toMatch(/Nie można odczytać/);
    expect(useAppStore.getState().canvasRequestedId).toBeNull();

    // With nothing asked for any more, the list's fallback works again.
    render(<CanvasView />);
    await server.flush();
    await server.answerList();
    await waitFor(() => expect(server.readIds()).toContain(ZOLW));
  });
});
