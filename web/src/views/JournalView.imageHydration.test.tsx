import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type AttachmentItem,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

// v0.50.1: on a cold start the journal's pictures showed "Image could not be loaded" until
// another view was opened and the journal again. The attachment index (`attachments.list`)
// arrives in the second phase of the start; before it, a bare `![[name.png]]` was guessed at the
// notebook's root, failed, and the picture kept that error after the right address came.

const RESOLVED =
  'asset://localhost/%2Fvault%2Fassets%2Fzdj%C4%99cie-%C5%BC%C3%B3%C5%82w.png';

const TURTLE: AttachmentItem = {
  id: 'att-zolw',
  path: 'assets/zdjęcie-żółw.png',
  name: 'zdjęcie-żółw.png',
  kind: 'image',
  sizeBytes: 2048,
  updatedAt: '2026-12-16',
  referencedBy: [],
  // What the browser (WASM) shell hands out: the picture's own address.
  previewUrl: RESOLVED,
};

/** The mock notebook, today's day holding the picture, with `attachments.list` held back. */
function coldStartTransport() {
  const inner = createMockTransport();
  let open: (() => void) | null = null;
  const gate = new Promise<void>((resolve) => {
    open = resolve;
  });
  const transport: RpcTransport = {
    kind: inner.kind,
    subscribe: (listener) => inner.subscribe(listener),
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      if (method === 'attachments.list') {
        await gate;
        const real = (await inner.call(method, params)) as RpcResult<'attachments.list'>;
        return { ...real, items: [...real.items, TURTLE] } as RpcResult<M>;
      }
      const result = await inner.call(method, params);
      if (method === 'journal.list') {
        const first = (result as RpcResult<'journal.list'>).days[0];
        if (first) {
          first.blocks = [
            ...first.blocks,
            {
              id: 'zolw-img',
              indent: 0,
              text: 'Żółw w ogrodzie ![[zdjęcie-żółw.png]]',
              links: [],
              tags: [],
            } as (typeof first.blocks)[number],
          ];
        }
      }
      return result;
    },
  };
  return { transport, release: () => open?.() };
}

const turtleImg = () =>
  Array.from(document.querySelectorAll<HTMLImageElement>('img.met-img__el')).find(
    (img) => img.alt === 'zdjęcie-żółw.png',
  ) ?? null;

afterEach(() => {
  useAppStore.getState().dispose();
});

describe('JournalView: pictures on a cold start', () => {
  it('waits calmly for the attachment index, then shows the picture without a view switch', async () => {
    const shell = coldStartTransport();
    render(<App client={new BrulionClient(shell.transport)} />);
    await screen.findByTestId('journal-view');
    await waitFor(() =>
      expect(
        screen
          .getAllByTestId('ofm-embed-image-placeholder')
          .some((el) => el.textContent?.includes('zdjęcie-żółw.png')),
      ).toBe(true),
    );
    // While the index is on its way: a placeholder, no doomed request, no error.
    expect(useAppStore.getState().attachmentsHydrated).toBe(false);
    expect(turtleImg()).toBeNull();
    expect(screen.queryByText('Nie udało się wczytać obrazu')).toBeNull();

    await act(async () => {
      shell.release();
    });
    await waitFor(() => expect(turtleImg()?.getAttribute('src')).toBe(RESOLVED));
    expect(screen.queryByText('Nie udało się wczytać obrazu')).toBeNull();
    expect(screen.getByTestId('journal-view')).not.toBeNull();
  });

  it('recovers a picture that failed once its address is corrected, without remounting', async () => {
    const shell = coldStartTransport();
    shell.release();
    render(<App client={new BrulionClient(shell.transport)} />);
    await screen.findByTestId('journal-view');
    await waitFor(() => expect(turtleImg()?.getAttribute('src')).toBe(RESOLVED));

    // The index loses the file for a moment: the bare name is guessed at the root and fails.
    act(() => {
      useAppStore.setState({ attachments: [] });
    });
    await waitFor(() => expect(turtleImg()?.getAttribute('src')).toBe('/zdjęcie-żółw.png'));
    const figure = turtleImg()?.closest('.met-img');
    fireEvent.error(turtleImg() as HTMLImageElement);
    expect(screen.getByText('Nie udało się wczytać obrazu')).not.toBeNull();

    act(() => {
      useAppStore.setState({ attachments: [TURTLE] });
    });
    await waitFor(() => expect(turtleImg()?.getAttribute('src')).toBe(RESOLVED));
    expect(turtleImg()?.closest('.met-img')).toBe(figure);
    expect(screen.queryByText('Nie udało się wczytać obrazu')).toBeNull();
  });
});
