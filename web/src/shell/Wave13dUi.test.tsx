import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { Suspense } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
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
import { lazyWithPreload } from './lazyShell';

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

function createTauriMockTransport(): RpcTransport {
  const base = createMockTransport();
  return {
    kind: 'tauri',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      const res = await base.call(method, params);
      if (method === 'app.bootstrap') {
        return {
          ...(res as RpcResult<'app.bootstrap'>),
          platform: 'linux',
          vaultPath: '/home/jan/Brulion',
        } as RpcResult<M>;
      }
      return res;
    },
    subscribe(listener) {
      return base.subscribe(listener);
    },
  };
}

function installMockTauriInvoke(
  handler: (cmd: string, args: Record<string, unknown>) => unknown,
) {
  let cbId = 1;
  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    if (cmd === 'plugin:event|listen') {
      return cbId++;
    }
    return handler(cmd, args);
  });
  window.__TAURI_INTERNALS__ = {
    invoke,
    convertFileSrc: vi.fn((p: string) => `asset://localhost/${encodeURIComponent(p)}`),
    transformCallback: vi.fn(() => cbId++),
    unregisterCallback: vi.fn(),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: vi.fn(),
  };
  return invoke;
}

async function openPdfDrawer() {
  await screen.findByTestId('journal-view');
  fireEvent.click(
    within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Załączniki' }),
  );
  const view = await screen.findByTestId('attachments-view');
  const pdfCard = within(view).getByTestId('attachment-card-att-redesign-spec-pdf');
  fireEvent.click(within(pdfCard).getByRole('button', { name: 'brulion-nocny2-spec.pdf' }));
  return within(view).findByTestId('attachment-preview-drawer');
}

beforeEach(() => {
  window.localStorage.clear();
  setViewportWidth(1280);
});

afterEach(() => {
  useAppStore.getState().dispose();
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
    .__TAURI_EVENT_PLUGIN_INTERNALS__;
  vi.restoreAllMocks();
});

describe('Wave 13D: Visual PDF preview, Gym quick access & lazy shell chunks', () => {
  it('renders the visual PDF preview fallback card with page sync, zoom and visibility toggle', async () => {
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    const drawer = await openPdfDrawer();

    const preview = within(drawer).getByTestId('pdf-visual-preview');
    expect(preview).toHaveAttribute('data-mode', 'fallback');
    expect(preview).toHaveAttribute('data-page', '1');
    expect(within(drawer).queryByTitle(/Podgląd PDF/)).not.toBeInTheDocument();

    const card = within(preview).getByTestId('pdf-preview-fallback-card');
    expect(within(card).getByTestId('pdf-preview-card-page')).toHaveTextContent('1 / 12');
    expect(within(card).getByText('Strona 1 / 12')).toBeInTheDocument();
    expect(within(preview).getByTestId('pdf-preview-native-hint')).toHaveTextContent('Tauri');
    expect(within(drawer).getByTestId('pdf-page-indicator')).toHaveTextContent('Strona 1 z 12');
    expect(within(drawer).getByTestId('pdf-page-prev')).toBeDisabled();

    fireEvent.click(within(drawer).getByTestId('pdf-page-next'));
    expect(within(drawer).getByTestId('pdf-page-indicator')).toHaveTextContent('Strona 2 z 12');
    expect(within(card).getByTestId('pdf-preview-card-page')).toHaveTextContent('2 / 12');
    expect(preview).toHaveAttribute('data-page', '2');

    fireEvent.click(within(drawer).getByTestId('pdf-page-next'));
    fireEvent.click(within(drawer).getByTestId('pdf-page-prev'));
    expect(within(drawer).getByTestId('pdf-page-indicator')).toHaveTextContent('Strona 2 z 12');

    // Zoom presets and stepping
    fireEvent.click(within(drawer).getByTestId('pdf-zoom-125'));
    expect(preview).toHaveAttribute('data-zoom', '125');
    expect(within(drawer).getByTestId('pdf-zoom-125')).toHaveAttribute('aria-pressed', 'true');
    fireEvent.click(within(drawer).getByTestId('pdf-zoom-in'));
    expect(preview).toHaveAttribute('data-zoom', '150');
    expect(within(drawer).getByTestId('pdf-zoom-in')).toBeDisabled();
    fireEvent.click(within(drawer).getByTestId('pdf-zoom-out'));
    expect(preview).toHaveAttribute('data-zoom', '125');

    // Open-external is a native-only affordance
    expect(within(drawer).queryByTestId('pdf-open-external')).not.toBeInTheDocument();

    // Preview toggle hides and restores the visual viewer
    fireEvent.click(within(drawer).getByTestId('pdf-preview-toggle'));
    expect(within(drawer).queryByTestId('pdf-visual-preview')).not.toBeInTheDocument();
    fireEvent.click(within(drawer).getByTestId('pdf-preview-toggle'));
    expect(within(drawer).getByTestId('pdf-visual-preview')).toHaveAttribute('data-page', '2');
  });

  it('syncs the native PDF iframe with outline headings, annotation jumps and zoom', async () => {
    installMockTauriInvoke((cmd, args) => {
      if (cmd === 'pdf_inspect') {
        return {
          path: String(args.relativePath ?? 'assets/brulion-nocny2-spec.pdf'),
          sizeBytes: 245760,
          outline: [
            { title: 'Wprowadzenie', level: 0, page: 1, top: 0 },
            { title: 'Paleta Nocny 2', level: 1, page: 5, top: 0.25 },
          ],
          annotations: [
            {
              page: 3,
              index: 0,
              kind: 'Text',
              text: 'Sprawdzić kontrast tła',
              author: 'Anna',
              left: 0.1,
              top: 0.1,
              width: 0.1,
              height: 0.04,
            },
          ],
        };
      }
      if (cmd === 'pdf_render_page') {
        return {
          page: Number(args.page ?? 1),
          totalPages: 12,
          width: 640,
          height: 905,
          pngDataUrl: '',
          text: '',
          textSpans: [],
          outline: [],
          annotations: [],
        };
      }
      return undefined;
    });

    const client = new BrulionClient(createTauriMockTransport());
    render(<App client={client} />);
    const drawer = await openPdfDrawer();

    const preview = within(drawer).getByTestId('pdf-visual-preview');
    expect(preview).toHaveAttribute('data-mode', 'native');
    expect(preview).toHaveAttribute('data-renderer', 'canvas');
    expect(preview).toHaveAttribute('data-page', '1');
    expect(preview).toHaveAttribute('data-zoom', '100');
    expect(within(preview).getByTestId('pdf-scroll')).toBeInTheDocument();
    expect(within(drawer).getByTestId('pdf-open-external')).toBeInTheDocument();

    const inspector = await within(drawer).findByTestId('pdf-inspector-panel');
    const outlineList = await within(inspector).findByTestId('pdf-outline-list');

    // Outline heading jump
    fireEvent.click(within(outlineList).getByRole('button', { name: /Paleta Nocny 2/ }));
    expect(within(drawer).getByTestId('pdf-page-indicator')).toHaveTextContent('Strona 5 z 12');
    expect(within(drawer).getByTestId('pdf-visual-preview')).toHaveAttribute('data-page', '5');
    expect(within(drawer).getByTestId('pdf-preview-active-chapter')).toHaveTextContent(
      'Paleta Nocny 2',
    );

    // Annotation jump (also restores a hidden preview)
    fireEvent.click(within(drawer).getByTestId('pdf-preview-toggle'));
    expect(within(drawer).queryByTestId('pdf-visual-preview')).not.toBeInTheDocument();
    fireEvent.click(within(inspector).getByTestId('pdf-annotation-jump-3-0'));
    expect(within(drawer).getByTestId('pdf-page-indicator')).toHaveTextContent('Strona 3 z 12');
    expect(within(drawer).getByTestId('pdf-visual-preview')).toHaveAttribute('data-page', '3');
    expect(within(drawer).getByTestId('pdf-preview-active-chapter')).toHaveTextContent(
      'Wprowadzenie',
    );

    // Zoom flows into the canvas preview
    fireEvent.click(within(drawer).getByTestId('pdf-zoom-150'));
    expect(within(drawer).getByTestId('pdf-visual-preview')).toHaveAttribute('data-zoom', '150');

    // Chapter ticks on the progress rail jump straight to outline pages
    fireEvent.click(within(drawer).getByRole('button', { name: /Przejdź do: Paleta Nocny 2/ }));
    expect(within(drawer).getByTestId('pdf-visual-preview')).toHaveAttribute('data-page', '5');
  });

  it('exposes a Gym command with the original dumbbell icon that opens Extensions with Gym focused', async () => {
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
    const input = await screen.findByLabelText('Wpisz polecenie lub nazwę strony…');
    fireEvent.change(input, { target: { value: 'trening' } });

    const gymOption = await screen.findByTestId('cmd-open-gym');
    expect(gymOption).toHaveTextContent('Siłownia: otwórz dziennik treningów');
    expect(gymOption.querySelector('[data-brulion-icon="dumbbell"]')).not.toBeNull();

    fireEvent.click(gymOption);

    const view = await screen.findByTestId('extensions-view');
    const card = within(view).getByTestId('extensions-gym-quick-card');
    await waitFor(() => {
      expect(card).toHaveAttribute('data-focused', 'true');
    });
    expect(document.activeElement).toBe(card);
    expect(useAppStore.getState().preferredExtensionId).toBeNull();
    expect(useAppStore.getState().activeDestination).toBe('extensions');
  });

  it('renders the Gym quick access card in Extensions with the dumbbell icon and quick actions', async () => {
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'extensions' });
    });
    const view = await screen.findByTestId('extensions-view');
    const card = within(view).getByTestId('extensions-gym-quick-card');

    expect(card).toHaveAttribute('data-focused', 'false');
    expect(card.querySelector('[data-brulion-icon="dumbbell"]')).not.toBeNull();
    expect(within(card).getByText('Siłownia — dziennik treningów')).toBeInTheDocument();
    expect(within(card).getByText('Gotowe')).toBeInTheDocument();
    expect(
      within(card).getByTestId('gym-quick-log-btn').querySelector('[data-brulion-icon="plus"]'),
    ).not.toBeNull();

    // Gym row in the installed list adopts the dumbbell icon; others keep the puzzle icon
    const gymRow = view.querySelector('[data-extension-id="ext-gym"]');
    expect(gymRow?.querySelector('[data-brulion-icon="dumbbell"]')).not.toBeNull();
    const habitsRow = view.querySelector('[data-extension-id="ext-habits"]');
    expect(habitsRow?.querySelector('[data-brulion-icon="puzzle"]')).not.toBeNull();

    // One-click quick log runs the Gym extension command
    const runSpy = vi.spyOn(client, 'call');
    fireEvent.click(within(card).getByTestId('gym-quick-log-btn'));
    await waitFor(() => {
      expect(runSpy).toHaveBeenCalledWith('extensions.runCommand', {
        extensionId: 'ext-gym',
        commandId: 'log-workout',
      });
    });

    // Opening Gym on web focuses the card and highlights the installed Gym row
    fireEvent.click(within(card).getByTestId('gym-quick-open-btn'));
    expect(card).toHaveAttribute('data-focused', 'true');
    expect(view.querySelector('.extension-row--gym-focused')).not.toBeNull();
  });

  it('renders lazily loaded views through the AppShell Suspense boundary', async () => {
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'graph' });
    });
    expect(await screen.findByTestId('graph-view')).toBeInTheDocument();
    expect(screen.queryByTestId('shell-lazy-fallback')).not.toBeInTheDocument();

    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'settings' });
    });
    expect(await screen.findByTestId('settings-view')).toBeInTheDocument();
    expect(screen.queryByTestId('shell-lazy-fallback')).not.toBeInTheDocument();

    // Lazy modals mount only while open
    expect(screen.queryByTestId('shortcuts-modal')).not.toBeInTheDocument();
    fireEvent.keyDown(window, { key: '/', ctrlKey: true });
    expect(await screen.findByTestId('shortcuts-modal')).toBeInTheDocument();
  });

  it('suspends cold lazy chunks and renders warmed chunks synchronously', async () => {
    const Cold = lazyWithPreload(() =>
      Promise.resolve({ default: () => <p>cold ready</p> }),
    );
    const { unmount } = render(
      <Suspense fallback={<span>cold fallback</span>}>
        <Cold />
      </Suspense>,
    );
    expect(screen.getByText('cold fallback')).toBeInTheDocument();
    expect(await screen.findByText('cold ready')).toBeInTheDocument();
    expect(Cold.isLoaded()).toBe(true);
    unmount();

    const Warm = lazyWithPreload(() =>
      Promise.resolve({ default: () => <p>warm ready</p> }),
    );
    await Warm.preload();
    render(
      <Suspense fallback={<span>warm fallback</span>}>
        <Warm />
      </Suspense>,
    );
    expect(screen.getByText('warm ready')).toBeInTheDocument();
    expect(screen.queryByText('warm fallback')).not.toBeInTheDocument();
  });
});
