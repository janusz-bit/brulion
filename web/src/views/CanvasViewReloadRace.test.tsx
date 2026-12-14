import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

// `canvas.read` is answered in the background (navigating to the board, switching boards,
// reloading a notebook) while the board is already shown from the store. A read for the board
// being edited must never wipe the user's unsaved cards, and a read that started before a save
// must never put the board back the way it was before that save.

function setDesktopViewport() {
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
  window.dispatchEvent(new Event('resize'));
}

/**
 * The mock notebook with `canvas.read` held while `hold` is on: each read takes its answer from
 * the notebook at the moment it was asked (as the real one does) and hands it over only when the
 * test calls `releaseReads()`.
 */
function deferredCanvasTransport() {
  const base = createMockTransport();
  let hold = false;
  let holdSave = false;
  const waiting: Array<() => void> = [];
  const waitingSaves: Array<() => void> = [];
  const transport: RpcTransport = {
    kind: base.kind,
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      const result = await base.call(method, params);
      if (method === 'canvas.read' && hold) {
        await new Promise<void>((resolve) => waiting.push(resolve));
      }
      if (method === 'canvas.save' && holdSave) {
        await new Promise<void>((resolve) => waitingSaves.push(resolve));
      }
      return result;
    },
    subscribe: (listener) => base.subscribe(listener),
  };
  return {
    transport,
    holdReads: () => {
      hold = true;
    },
    holdSaves: () => {
      holdSave = true;
    },
    pendingSaves: () => waitingSaves.length,
    releaseSaves: async () => {
      holdSave = false;
      await act(async () => {
        for (const resolve of waitingSaves.splice(0)) resolve();
        await new Promise((r) => setTimeout(r, 0));
      });
    },
    pendingReads: () => waiting.length,
    releaseReads: async () => {
      hold = false;
      await act(async () => {
        for (const resolve of waiting.splice(0)) resolve();
        await new Promise((r) => setTimeout(r, 0));
      });
    },
  };
}

async function openApp() {
  setDesktopViewport();
  const server = deferredCanvasTransport();
  const client = new BrulionClient(server.transport);
  render(<App client={client} />);
  await screen.findByTestId('journal-view');
  return { server, client };
}

async function openBoard() {
  fireEvent.click(
    within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Tablica' }),
  );
  const view = await screen.findByTestId('canvas-view');
  await within(view).findByTestId('canvas-node-cn-1');
  return view;
}

describe('CanvasView and background canvas.read reloads', () => {
  it('keeps an unsaved new card when the board read started by navigation arrives late', async () => {
    const { server } = await openApp();
    server.holdReads();
    const view = await openBoard();
    expect(server.pendingReads()).toBeGreaterThan(0);

    fireEvent.click(within(view).getByRole('button', { name: 'Dodaj kartę' }));
    expect(within(view).getByText('Nowa karta')).toBeInTheDocument();
    expect(within(view).getByText('Niezapisane zmiany')).toBeInTheDocument();
    expect(within(view).getByText(/5 kart/)).toBeInTheDocument();

    await server.releaseReads();

    expect(within(view).getByText('Nowa karta')).toBeInTheDocument();
    expect(within(view).getByText('Niezapisane zmiany')).toBeInTheDocument();
    expect(within(view).getByText(/5 kart/)).toBeInTheDocument();
    expect(within(view).getByTestId('canvas-undo-btn')).not.toBeDisabled();
  });

  it('keeps the saved board when an older board read arrives after the save (UI)', async () => {
    const { server, client } = await openApp();
    server.holdReads();
    const view = await openBoard();
    expect(server.pendingReads()).toBeGreaterThan(0);

    fireEvent.click(within(view).getByRole('button', { name: 'Dodaj kartę' }));
    fireEvent.click(within(view).getByRole('button', { name: 'Zapisz tablicę' }));
    await within(view).findByTestId('canvas-saved-indicator');

    await server.releaseReads();

    expect(within(view).getByText('Nowa karta')).toBeInTheDocument();
    expect(within(view).getByTestId('canvas-saved-indicator')).toBeInTheDocument();
    expect(within(view).queryByText('Niezapisane zmiany')).not.toBeInTheDocument();
    expect(useAppStore.getState().activeCanvas?.nodes).toHaveLength(5);
    const reread = await client.call('canvas.read', { canvasId: 'canvas-main' });
    expect(reread.nodes.map((n) => n.text)).toContain('Nowa karta');
  });

  it('keeps the saved activeCanvas in the store when an older loadCanvas resolves after saveCanvas', async () => {
    const { server } = await openApp();
    const before = useAppStore.getState().activeCanvas;
    expect(before?.id).toBe('canvas-main');

    server.holdReads();
    let loaded = false;
    const load = useAppStore
      .getState()
      .loadCanvas('canvas-main')
      .then(() => {
        loaded = true;
      });
    await waitFor(() => expect(server.pendingReads()).toBe(1));

    const edited = {
      ...before!,
      nodes: [
        ...before!.nodes,
        {
          id: 'cn-zolw',
          kind: 'text' as const,
          x: 10,
          y: 10,
          width: 200,
          height: 100,
          text: 'Zażółć gęślą jaźń — zapisane',
          color: 'default',
        },
      ],
    };
    await act(async () => {
      await useAppStore.getState().saveCanvas(edited);
    });
    expect(useAppStore.getState().activeCanvas?.nodes).toHaveLength(5);

    await server.releaseReads();
    await load;
    expect(loaded).toBe(true);

    const after = useAppStore.getState().activeCanvas;
    expect(after?.nodes).toHaveLength(5);
    expect(after?.nodes.map((n) => n.text)).toContain('Zażółć gęślą jaźń — zapisane');
  });

  it('keeps a card added while the save is on its way marked as unsaved', async () => {
    const { server, client } = await openApp();
    const view = await openBoard();

    fireEvent.click(within(view).getByRole('button', { name: 'Dodaj kartę' }));
    server.holdSaves();
    fireEvent.click(within(view).getByRole('button', { name: 'Zapisz tablicę' }));
    await waitFor(() => expect(server.pendingSaves()).toBe(1));

    // A second card while the first save has not answered yet.
    fireEvent.click(within(view).getByRole('button', { name: 'Dodaj kartę' }));
    expect(within(view).getAllByText('Nowa karta')).toHaveLength(2);

    await server.releaseSaves();

    expect(within(view).getAllByText('Nowa karta')).toHaveLength(2);
    expect(within(view).getByText(/6 kart/)).toBeInTheDocument();
    expect(within(view).getByText('Niezapisane zmiany')).toBeInTheDocument();
    expect(within(view).queryByTestId('canvas-saved-indicator')).not.toBeInTheDocument();
    const reread = await client.call('canvas.read', { canvasId: 'canvas-main' });
    expect(reread.nodes).toHaveLength(5);
  });

  it('switching to a different board replaces the unsaved draft and starts a fresh history', async () => {
    await openApp();
    const view = await openBoard();

    fireEvent.click(within(view).getByRole('button', { name: 'Dodaj kartę' }));
    expect(within(view).getByText('Niezapisane zmiany')).toBeInTheDocument();

    await act(async () => {
      await useAppStore.getState().loadCanvas('Projekty/Łąka.canvas');
    });

    await waitFor(() => {
      expect(within(view).queryByTestId('canvas-node-cn-1')).not.toBeInTheDocument();
    });
    expect(within(view).queryByText('Nowa karta')).not.toBeInTheDocument();
    expect(within(view).queryByText('Niezapisane zmiany')).not.toBeInTheDocument();
    expect(within(view).getByText(/0 kart/)).toBeInTheDocument();
    expect(within(view).getByTestId('canvas-undo-btn')).toBeDisabled();
  });

  it('a clean board takes a newer version of the same board from the notebook', async () => {
    const { client } = await openApp();
    const view = await openBoard();
    expect(within(view).queryByText('Niezapisane zmiany')).not.toBeInTheDocument();

    const current = await client.call('canvas.read', { canvasId: 'canvas-main' });
    await client.call('canvas.save', {
      canvas: {
        ...current,
        nodes: current.nodes.map((n) =>
          n.id === 'cn-1' ? { ...n, text: 'Zsynchronizowano z innego urządzenia — ąćęłńóśźż' } : n,
        ),
      },
    });

    await act(async () => {
      await useAppStore.getState().loadCanvas('canvas-main');
    });

    await waitFor(() => {
      expect(
        within(within(view).getByTestId('canvas-node-cn-1')).getByText(
          'Zsynchronizowano z innego urządzenia — ąćęłńóśźż',
        ),
      ).toBeInTheDocument();
    });
    expect(within(view).queryByText('Niezapisane zmiany')).not.toBeInTheDocument();
  });
});
