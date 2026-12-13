import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type ExtNodeDto,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { ExtensionViewRenderer } from '@/shell/ExtensionViewRenderer';
import { useAppStore } from '@/store/appStore';

/**
 * Exact ExtUiNode trees emitted by Rust `extensions_sandbox_render_view`
 * (`rust/crates/brulion-app-shell/src/extensions_m9b.rs`).
 */
type BuiltinSandboxId = 'silownia' | 'nawyki' | 'fiszki' | 'asystent';

const SANDBOX_ROOTS: Record<BuiltinSandboxId, ExtNodeDto> = {
  silownia: {
    type: 'stack',
    children: [
      {
        type: 'header',
        title: 'Dziennik treningowy',
        text: 'Interaktywny widok piaskownicy WASM dla treningów i serii.',
      },
      {
        type: 'stats',
        items: [
          { label: 'Data', value: '2026-12-10', tone: 'accent' },
          { label: 'Strony notatnika', value: '5', tone: '' },
          { label: 'Otwarte zadania', value: '3', tone: 'success' },
        ],
      },
      {
        type: 'card',
        children: [
          { type: 'heading', level: 3, text: 'Szybkie akcje' },
          {
            type: 'row',
            bare: true,
            children: [
              {
                type: 'button',
                label: 'Zapisz serię',
                actionId: 'log_set',
                payload: {},
                primary: true,
                tone: 'accent',
                icon: '',
                hint: '',
                key: '',
              },
              {
                type: 'button',
                label: 'Odśwież',
                actionId: 'refresh',
                payload: {},
                primary: false,
                tone: '',
                icon: '',
                hint: '',
                key: '',
              },
            ],
          },
        ],
      },
    ],
  },
  nawyki: {
    type: 'stack',
    children: [
      {
        type: 'header',
        title: 'Przegląd nawyków',
        text: 'Śledzenie codziennych nawyków i postępów w notatniku.',
      },
      {
        type: 'stats',
        items: [
          { label: 'Dziś', value: '2026-12-10', tone: 'accent' },
          { label: 'Śledzone tagi', value: '4', tone: '' },
          { label: 'Zadania', value: '6', tone: 'success' },
        ],
      },
      {
        type: 'card',
        children: [
          { type: 'heading', level: 3, text: 'Szybkie akcje' },
          {
            type: 'row',
            bare: true,
            children: [
              {
                type: 'button',
                label: 'Odznacz nawyk',
                actionId: 'quick_checkin',
                payload: {},
                primary: true,
                tone: 'accent',
                icon: '',
                hint: '',
                key: '',
              },
              {
                type: 'button',
                label: 'Odśwież podsumowanie',
                actionId: 'refresh',
                payload: {},
                primary: false,
                tone: '',
                icon: '',
                hint: '',
                key: '',
              },
            ],
          },
        ],
      },
    ],
  },
  fiszki: {
    type: 'stack',
    children: [
      {
        type: 'header',
        title: 'Fiszki FSRS',
        text: 'Powtórki interwałowe i szybkie tworzenie fiszek z notatek.',
      },
      {
        type: 'stats',
        items: [
          { label: 'Notatki', value: '5', tone: 'accent' },
          { label: 'Tagi', value: '4', tone: '' },
          { label: 'Otwarte zadania', value: '3', tone: 'success' },
        ],
      },
      {
        type: 'card',
        children: [
          { type: 'heading', level: 3, text: 'Szybkie akcje' },
          {
            type: 'row',
            bare: true,
            children: [
              {
                type: 'button',
                label: 'Dodaj fiszkę',
                actionId: 'make_flashcard',
                payload: {},
                primary: true,
                tone: 'accent',
                icon: '',
                hint: '',
                key: '',
              },
              {
                type: 'button',
                label: 'Odśwież',
                actionId: 'refresh',
                payload: {},
                primary: false,
                tone: '',
                icon: '',
                hint: '',
                key: '',
              },
            ],
          },
        ],
      },
    ],
  },
  asystent: {
    type: 'stack',
    children: [
      {
        type: 'header',
        title: 'Asystent AI',
        text: 'Podsumowania stron, pytania o kontekst i szybkie akcje na notatniku.',
      },
      {
        type: 'stats',
        items: [
          { label: 'Data', value: '2026-12-10', tone: 'accent' },
          { label: 'Notatki w kontekście', value: '5', tone: '' },
          { label: 'Otwarte zadania', value: '3', tone: 'success' },
        ],
      },
      {
        type: 'card',
        children: [
          { type: 'heading', level: 3, text: 'Szybkie akcje' },
          {
            type: 'row',
            bare: true,
            children: [
              {
                type: 'button',
                label: 'Sprawdź stan kontekstu',
                actionId: 'check_context',
                payload: {},
                primary: true,
                tone: 'accent',
                icon: '',
                hint: '',
                key: '',
              },
              {
                type: 'button',
                label: 'Odśwież',
                actionId: 'refresh',
                payload: {},
                primary: false,
                tone: '',
                icon: '',
                hint: '',
                key: '',
              },
            ],
          },
        ],
      },
    ],
  },
};

function createWasmSandboxTransport(
  onSandboxCall?: (params: RpcParams<'extensions.sandboxRenderView'>) => void,
): RpcTransport {
  const base = createMockTransport();
  return {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      if (method === 'extensions.sandboxRenderView') {
        const p = params as RpcParams<'extensions.sandboxRenderView'>;
        onSandboxCall?.(p);
        const root: ExtNodeDto =
          p.extensionId in SANDBOX_ROOTS
            ? SANDBOX_ROOTS[p.extensionId as BuiltinSandboxId]
            : SANDBOX_ROOTS.silownia;
        const withFeedback: ExtNodeDto =
          p.action && root.type === 'stack'
            ? {
                type: 'stack',
                children: [
                  ...root.children,
                  {
                    type: 'alert',
                    title: '',
                    text:
                      p.action === 'log_set'
                        ? 'Otwarto formularz serii treningowej'
                        : `Wykonano akcję ${p.action}`,
                    tone: 'info',
                  },
                ],
              }
            : root;
        return {
          ok: true,
          extensionId: p.extensionId,
          viewId: p.viewId ?? 'main',
          title: p.extensionId,
          runtime: 'wasm-sandbox',
          root: withFeedback as unknown as Record<string, unknown>,
          logs: [
            `sandbox render ${p.extensionId}/${p.viewId ?? 'main'} (2026-12-10)`,
            ...(p.action ? [`action dispatched: ${p.action}`] : []),
          ],
          durationMs: 1,
          ...(p.action === 'log_set'
            ? {
                message: 'Otwarto formularz serii treningowej',
                question: {
                  serial: 1,
                  extensionId: 'silownia',
                  extensionTitle: 'Siłownia',
                  kind: 'form' as const,
                  title: 'Zapisz serię treningową',
                  details: '',
                  placeholder: '',
                  options: [],
                  fields: [
                    {
                      key: 'exercise',
                      kind: 'text' as const,
                      label: 'Ćwiczenie',
                      placeholder: 'Przysiad',
                      unit: '',
                      textValue: '',
                      numberValue: 0,
                      step: 1,
                    },
                  ],
                },
              }
            : p.action
              ? { message: `Wykonano akcję ${p.action}` }
              : {}),
        } as RpcResult<M>;
      }
      const res = await base.call(method, params);
      if (method === 'app.bootstrap') {
        return {
          ...(res as RpcResult<'app.bootstrap'>),
          platform: 'web',
        } as RpcResult<M>;
      }
      return res;
    },
    subscribe(listener) {
      return base.subscribe(listener);
    },
  };
}

beforeEach(() => {
  window.localStorage.clear();
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: 1280,
  });
  window.dispatchEvent(new Event('resize'));
});

afterEach(() => {
  useAppStore.getState().dispose();
  delete window.__TAURI_INTERNALS__;
  vi.restoreAllMocks();
});

describe('M11: WASM Sandbox Extension Live View rendering and actions', () => {
  it.each<{
    extId: BuiltinSandboxId;
    heading: string;
    statLabel: string;
    statValue: string;
    buttonLabel: string;
    expectedAction: string;
  }>([
    {
      extId: 'silownia',
      heading: 'Dziennik treningowy',
      statLabel: 'Strony notatnika',
      statValue: '5',
      buttonLabel: 'Zapisz serię',
      expectedAction: 'log_set',
    },
    {
      extId: 'nawyki',
      heading: 'Przegląd nawyków',
      statLabel: 'Śledzone tagi',
      statValue: '4',
      buttonLabel: 'Odznacz nawyk',
      expectedAction: 'quick_checkin',
    },
    {
      extId: 'fiszki',
      heading: 'Fiszki FSRS',
      statLabel: 'Notatki',
      statValue: '5',
      buttonLabel: 'Dodaj fiszkę',
      expectedAction: 'make_flashcard',
    },
    {
      extId: 'asystent',
      heading: 'Asystent AI',
      statLabel: 'Notatki w kontekście',
      statValue: '5',
      buttonLabel: 'Sprawdź stan kontekstu',
      expectedAction: 'check_context',
    },
  ])(
    'renders $extId sandbox ExtUiNode tree with headings, stats, and interactive actions',
    ({ extId, heading, statLabel, statValue, buttonLabel, expectedAction }) => {
      const onAction = vi.fn();
      render(
        <ExtensionViewRenderer
          node={SANDBOX_ROOTS[extId]}
          activeViewId="main"
          onAction={onAction}
          onOpenView={vi.fn()}
          onRunCommand={vi.fn()}
          onOpenPage={vi.fn()}
        />,
      );

      expect(screen.getByRole('heading', { name: heading })).toBeInTheDocument();
      expect(screen.getByText(statLabel)).toBeInTheDocument();
      expect(screen.getByText(statValue)).toBeInTheDocument();

      const btn = screen.getByRole('button', { name: buttonLabel });
      expect(btn).not.toBeDisabled();
      fireEvent.click(btn);
      expect(onAction).toHaveBeenCalledWith(expectedAction, {}, {});
    },
  );

  it('defensively normalizes legacy kind/action sandbox nodes and unknown shapes without rendering blank', () => {
    const onAction = vi.fn();
    const legacyNode = {
      kind: 'stack',
      gap: 12,
      children: [
        { kind: 'heading', level: 2, text: 'Legacy Sandbox View' },
        {
          kind: 'stats',
          items: [{ label: 'Pages', value: '9', tone: 'accent' }],
        },
        {
          kind: 'row',
          children: [
            { kind: 'button', label: 'Legacy Refresh', action: 'refresh', primary: true },
          ],
        },
        { kind: 'mystery-widget', text: 'Graceful fallback content' },
      ],
    } as unknown as ExtNodeDto;

    render(
      <ExtensionViewRenderer
        node={legacyNode}
        onAction={onAction}
        onOpenView={vi.fn()}
        onRunCommand={vi.fn()}
        onOpenPage={vi.fn()}
      />,
    );

    expect(screen.getByText('Legacy Sandbox View')).toBeInTheDocument();
    expect(screen.getByText('Pages')).toBeInTheDocument();
    expect(screen.getByText('9')).toBeInTheDocument();
    expect(screen.getByText('Graceful fallback content')).toBeInTheDocument();

    const refreshBtn = screen.getByRole('button', { name: 'Legacy Refresh' });
    expect(refreshBtn).not.toBeDisabled();
    fireEvent.click(refreshBtn);
    expect(onAction).toHaveBeenCalledWith('refresh', {}, {});
  });

  it('renders built-in Live Views in browser WASM mode and dispatches button actions through extensions.sandboxRenderView', async () => {
    const sandboxCalls: Array<RpcParams<'extensions.sandboxRenderView'>> = [];
    const client = new BrulionClient(
      createWasmSandboxTransport((params) => sandboxCalls.push(params)),
    );
    render(<App client={client} />);

    await screen.findByTestId('journal-view');
    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Rozszerzenia' }),
    );
    const view = await screen.findByTestId('extensions-view');

    const gymRow = view.querySelector('[data-extension-id="ext-gym"]') as HTMLElement;
    expect(gymRow).not.toBeNull();
    const openLiveBtn = await within(gymRow).findByRole('button', { name: 'Otwórz widok na żywo' });
    fireEvent.click(openLiveBtn);

    const livePanel = await within(view).findByTestId('extensions-live-panel');
    await waitFor(() => {
      expect(
        within(livePanel).getByRole('heading', { name: 'Dziennik treningowy' }),
      ).toBeInTheDocument();
    });

    // Desktop-only Exercise Encyclopedia toggle must not appear in browser WASM mode
    expect(
      within(livePanel).queryByRole('button', { name: 'Encyklopedia ćwiczeń' }),
    ).not.toBeInTheDocument();

    // Clicking "Zapisz serię" dispatches action: 'log_set' to extensions.sandboxRenderView
    fireEvent.click(within(livePanel).getByRole('button', { name: 'Zapisz serię' }));
    await waitFor(() => {
      expect(sandboxCalls).toContainEqual(
        expect.objectContaining({
          extensionId: 'silownia',
          viewId: 'main',
          action: 'log_set',
        }),
      );
    });
    expect(
      within(livePanel).getByText('Otwarto formularz serii treningowej'),
    ).toBeInTheDocument();

    // Switching to Habits pill renders Habits Live View cleanly
    fireEvent.click(within(livePanel).getByRole('button', { name: 'Nawyki' }));
    await waitFor(() => {
      expect(
        within(livePanel).getByRole('heading', { name: 'Przegląd nawyków' }),
      ).toBeInTheDocument();
    });
  });

  it('hides contributions, removes disabled extensions from Live View/Console, and gates Habits, Flashcards, and Gym views', async () => {
    const client = new BrulionClient(createWasmSandboxTransport());
    render(<App client={client} />);

    await screen.findByTestId('journal-view');
    const rail = screen.getByTestId('desktop-rail');

    // Native Gym destination is shown in the rail (without duplicating the silownia sidebar contribution).
    expect(rail.querySelector('[data-destination="gym"]')).not.toBeNull();
    expect(screen.queryByTestId('ext-contrib-sidebar-quick-log-set')).toBeNull();

    fireEvent.click(within(rail).getByRole('button', { name: 'Rozszerzenia' }));
    const view = await screen.findByTestId('extensions-view');

    // Open Siłownia Live View first so we verify active Live View clears when disabled.
    const gymRow = view.querySelector('[data-extension-id="ext-gym"]') as HTMLElement;
    fireEvent.click(await within(gymRow).findByRole('button', { name: 'Otwórz widok na żywo' }));
    const livePanelBefore = await within(view).findByTestId('extensions-live-panel');
    await waitFor(() => {
      expect(
        within(livePanelBefore).getByRole('heading', { name: 'Dziennik treningowy' }),
      ).toBeInTheDocument();
    });

    // Return to Installed tab and turn off Siłownia, Nawyki, and Fiszki.
    fireEvent.click(within(view).getByRole('tab', { name: 'Zainstalowane' }));
    for (const extName of ['Siłownia', 'Nawyki', 'Fiszki']) {
      const sw = within(view).getByRole('switch', { name: `Przełącz rozszerzenie ${extName}` });
      expect(sw).toHaveAttribute('aria-checked', 'true');
      fireEvent.click(sw);
      await waitFor(() => {
        expect(sw).toHaveAttribute('aria-checked', 'false');
      });
    }

    // Gym rail destination disappears immediately when Siłownia is turned off.
    await waitFor(() => {
      expect(rail.querySelector('[data-destination="gym"]')).toBeNull();
      expect(screen.queryByTestId('ext-contrib-sidebar-quick-log-set')).toBeNull();
    });

    // Live View omits disabled extensions and no longer renders Siłownia's view.
    fireEvent.click(within(view).getByRole('tab', { name: 'Widok na żywo' }));
    const livePanel = await within(view).findByTestId('extensions-live-panel');
    await waitFor(() => {
      expect(within(livePanel).queryByRole('button', { name: 'Siłownia' })).toBeNull();
      expect(within(livePanel).queryByRole('button', { name: 'Nawyki' })).toBeNull();
      expect(within(livePanel).queryByRole('button', { name: 'Fiszki' })).toBeNull();
      expect(within(livePanel).getByRole('button', { name: 'Asystent' })).toBeInTheDocument();
    });

    // Luau Console target selector omits disabled extensions.
    fireEvent.click(within(view).getByRole('tab', { name: 'Konsola Luau' }));
    const consolePanel = await within(view).findByTestId('luau-console-panel');
    const selectOptions = Array.from(
      consolePanel.querySelectorAll<HTMLOptionElement>('select option'),
    ).map((opt) => opt.value);
    expect(selectOptions).not.toContain('silownia');
    expect(selectOptions).not.toContain('nawyki');
    expect(selectOptions).not.toContain('fiszki');
    expect(selectOptions).toContain('asystent');

    // Disabled extensions disappear completely from the desktop rail (P0-1).
    await waitFor(() => {
      expect(within(rail).queryByRole('button', { name: 'Fiszki' })).toBeNull();
      expect(within(rail).queryByRole('button', { name: 'Nawyki' })).toBeNull();
      expect(within(rail).queryByRole('button', { name: 'Siłownia' })).toBeNull();
    });

    // If a stale tab or deep link lands on a disabled extension's view, it still shows a safe
    // plugin-disabled card with a Turn On button that restores both the view and the rail entry.
    await act(async () => {
      useAppStore.setState({ activeDestination: 'habits' });
    });
    expect(await screen.findByTestId('habits-plugin-disabled')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('habits-plugin-enable-btn'));
    await waitFor(() => {
      expect(screen.queryByTestId('habits-plugin-disabled')).toBeNull();
      expect(screen.getByTestId('habits-kpi-strip')).toBeInTheDocument();
      expect(within(rail).getByRole('button', { name: 'Nawyki' })).toBeInTheDocument();
    });

    await act(async () => {
      useAppStore.setState({ activeDestination: 'flashcards' });
    });
    expect(await screen.findByTestId('flashcards-plugin-disabled')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('flashcards-plugin-enable-btn'));
    await waitFor(() => {
      expect(screen.queryByTestId('flashcards-plugin-disabled')).toBeNull();
      expect(screen.getByTestId('flashcards-summary')).toBeInTheDocument();
      expect(within(rail).getByRole('button', { name: 'Fiszki' })).toBeInTheDocument();
    });

    await act(async () => {
      useAppStore.setState({ activeDestination: 'gym' });
    });
    expect(await screen.findByTestId('gym-plugin-disabled')).toBeInTheDocument();
  });
});
