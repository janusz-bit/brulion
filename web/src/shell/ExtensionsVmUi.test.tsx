import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type ExtNodeDto,
  type PlatformKind,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { ExtensionViewRenderer } from '@/shell/ExtensionViewRenderer';
import { useAppStore } from '@/store/appStore';

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

function createPlatformTransport(platform: PlatformKind): RpcTransport {
  const base = createMockTransport();
  return {
    kind: platform === 'web' ? 'mock' : 'tauri',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      const res = await base.call(method, params);
      if (method === 'app.bootstrap') {
        return {
          ...(res as RpcResult<'app.bootstrap'>),
          platform,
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

async function openExtensionsView() {
  await screen.findByTestId('journal-view');
  fireEvent.click(
    within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Rozszerzenia' }),
  );
  return screen.findByTestId('extensions-view');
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

describe('Wave 10: Live Luau Extensions VM, Gym Log, ViewRenderer & Console UI', () => {
  it('shows non-Tauri WASM sandbox notice and keeps extensions list and Luau console usable', async () => {
    const client = new BrulionClient(createPlatformTransport('web'));
    render(<App client={client} />);

    const view = await openExtensionsView();
    expect(within(view).getByTestId('ext-vm-web-notice')).toBeInTheDocument();
    expect(within(view).getByTestId('ext-runtime-badge')).toHaveAttribute('data-runtime', 'wasm');
    expect(within(view).getByText('Siłownia')).toBeInTheDocument();

    fireEvent.click(within(view).getByRole('tab', { name: 'Konsola Luau' }));
    const editor = await within(view).findByTestId('luau-console-editor');
    expect(editor).not.toBeDisabled();
  });

  it('opens the extensions list as usual after the gym was opened with its shortcut', async () => {
    const client = new BrulionClient(createPlatformTransport('web'));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    await act(() => useAppStore.getState().openGymShortcut());
    expect(useAppStore.getState().activeDestination).toBe('gym');

    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Rozszerzenia' }),
    );
    const view = await screen.findByTestId('extensions-view');
    expect(within(view).getByText('Siłownia')).toBeInTheDocument();
    // A launch the view found pending would have taken the focus to the gym's card.
    const gymCard = within(view).getByTestId('extensions-gym-quick-card');
    expect(gymCard).toHaveAttribute('data-focused', 'false');
    expect(gymCard).not.toHaveFocus();
  });

  it('runs the real VM command from the Gym quick-log button, not the shell\'s advertised id (BUG-D3)', async () => {
    const invoke = installMockTauriInvoke((cmd) => {
      switch (cmd) {
        case 'ext_vm_list':
          return {
            available: true,
            vmVersion: 'Luau 0.748',
            activeVaultPath: '/vault',
            extensions: [
              {
                id: 'silownia',
                name: 'Siłownia',
                description: 'Dziennik siłowni',
                builtin: true,
                enabled: true,
                permissions: ['write'],
                // The WASM plugin's manifest has no `log-workout`: `start` is its quick action.
                commands: [
                  { id: 'add-set', label: 'Dodaj serię' },
                  { id: 'start', label: 'Siłownia: zacznij trening' },
                ],
                views: [{ id: 'today', title: 'Dziś' }],
                errors: [],
              },
            ],
          };
        case 'ext_vm_run_command':
          return {
            ok: true,
            output: '',
            value: null,
            logs: [],
            toast: 'Zaczęto trening',
            mutatedPaths: [],
            elapsedMs: 2,
          };
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createPlatformTransport('linux'));
    render(<App client={client} />);
    const view = await openExtensionsView();
    await waitFor(() => {
      expect(within(view).getByText('VM: Luau 0.748')).toBeInTheDocument();
    });

    const btn = within(view).getByTestId('gym-quick-log-btn');
    await waitFor(() => expect(btn).toHaveAttribute('title', 'Siłownia: zacznij trening'));
    fireEvent.click(btn);

    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'ext_vm_run_command',
        expect.objectContaining({ extensionId: 'silownia', commandId: 'start' }),
        undefined,
      );
    });
    expect(invoke).not.toHaveBeenCalledWith(
      'ext_vm_run_command',
      expect.objectContaining({ commandId: expect.stringMatching(/log-workout|silownia\//) }),
      undefined,
    );
  });

  it('opens Gym Log Live View, dispatches actions, searches offline Exercise Encyclopedia, and runs Luau Console', async () => {
    let setsCount = 3;

    const buildGymView = (): ExtNodeDto => ({
      type: 'stack',
      children: [
        {
          type: 'header',
          title: 'Siłownia',
          text: 'Treningi w dzienniku',
          button: { type: 'runCommand', label: 'Zacznij trening', commandId: 'start', icon: 'play' },
        },
        {
          type: 'tabs',
          label: 'Widoki siłowni',
          selected: 'today',
          items: [
            { label: 'Dziś', icon: '', viewId: 'today', params: {}, selected: true },
            { label: 'Katalog', icon: 'search', viewId: 'catalog', params: {}, selected: false },
          ],
        },
        {
          type: 'stats',
          items: [{ label: 'Serie', value: `${setsCount}×5`, tone: 'accent' }],
        },
        {
          type: 'card',
          children: [
            {
              type: 'row',
              bare: false,
              children: [
                {
                  type: 'checkbox',
                  label: 'Przysiad',
                  checked: false,
                  state: 'open',
                  actionId: 'toggle',
                  payload: { ref: 'journals/2026-12-08.md#L2@abc' },
                  menu: [],
                },
                {
                  type: 'text',
                  text: `100 kg ${setsCount}×5`,
                  icon: '',
                  tone: '',
                  muted: true,
                },
              ],
            },
            {
              type: 'row',
              bare: false,
              children: [
                {
                  type: 'stepper',
                  value: 100,
                  step: 2.5,
                  unit: 'kg',
                  actionId: 'weight',
                  payload: { ref: 'journals/2026-12-08.md#L2@abc' },
                },
                {
                  type: 'button',
                  label: '+ seria',
                  actionId: 'addSet',
                  payload: { ref: 'journals/2026-12-08.md#L2@abc' },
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
    });

    const invoke = installMockTauriInvoke((cmd, args) => {
      switch (cmd) {
        case 'ext_vm_list':
          return {
            available: true,
            vmVersion: 'Luau 0.748',
            activeVaultPath: '/vault',
            extensions: [
              {
                id: 'silownia',
                name: 'Siłownia',
                description: 'Dziennik siłowni',
                builtin: true,
                enabled: true,
                permissions: ['write'],
                commands: [{ id: 'start', label: 'Zacznij trening' }],
                views: [
                  { id: 'today', title: 'Dziś' },
                  { id: 'catalog', title: 'Katalog ćwiczeń' },
                ],
                errors: [],
              },
              {
                id: 'nawyki',
                name: 'Nawyki',
                description: 'Nawyki',
                builtin: true,
                enabled: true,
                permissions: ['write'],
                commands: [],
                views: [{ id: 'month', title: 'Miesiąc' }],
                errors: [],
              },
            ],
          };
        case 'ext_vm_render_view':
          return {
            extensionId: String(args.extensionId ?? 'silownia'),
            viewId: String(args.viewId ?? 'today'),
            title: 'Siłownia',
            root: buildGymView(),
            logs: ['loaded today workout'],
            elapsedMs: 3,
          };
        case 'ext_vm_dispatch_action':
          if (args.actionId === 'addSet') {
            setsCount += 1;
            return {
              ok: true,
              view: {
                extensionId: 'silownia',
                viewId: 'today',
                title: 'Siłownia',
                root: buildGymView(),
                logs: [],
                elapsedMs: 4,
              },
              toast: 'Dodano serię',
              toastTone: 'success',
              mutatedPaths: ['journals/2026-12-08.md'],
            };
          }
          if (args.actionId === 'addToToday') {
            return {
              ok: true,
              view: {
                extensionId: 'silownia',
                viewId: 'today',
                title: 'Siłownia',
                root: buildGymView(),
                logs: [],
                elapsedMs: 3,
              },
              toast: '„Przysiad ze sztangą” w dzisiejszym treningu',
              toastTone: 'success',
              mutatedPaths: ['journals/2026-12-08.md'],
            };
          }
          return {
            ok: true,
            view: {
              extensionId: 'silownia',
              viewId: 'today',
              title: 'Siłownia',
              root: buildGymView(),
              logs: [],
              elapsedMs: 2,
            },
            mutatedPaths: [],
          };
        case 'ext_vm_exercises_search':
          return {
            total: 1,
            locale: 'pl',
            muscles: [{ id: 'quadriceps', label: 'czworogłowe uda', count: 42 }],
            items: [
              {
                id: 'back-squat',
                name: 'Przysiad ze sztangą',
                namePl: 'Przysiad ze sztangą',
                nameEn: 'Back squat',
                aliases: ['Przysiad'],
                primaryMuscles: ['quadriceps'],
                primaryMuscleLabels: ['czworogłowe uda'],
                secondaryMuscles: ['glutes'],
                secondaryMuscleLabels: ['pośladki'],
                equipment: 'barbell',
                equipmentLabel: 'sztanga',
                category: 'strength',
                categoryLabel: 'siłowe',
                level: 'beginner',
                levelLabel: 'początkujący',
                instructions: ['Ustaw sztangę na górnej części pleców.', 'Zejdź do pełnego przysiadu.'],
              },
            ],
          };
        case 'ext_vm_eval_console': {
          const code = String(args.code ?? '');
          if (code.includes('bad_syntax')) {
            return {
              ok: false,
              status: 'error',
              output: '',
              value: null,
              logs: [],
              elapsedMs: 1,
              mutatedPaths: [],
              error: 'console:1: Expected identifier',
            };
          }
          return {
            ok: true,
            status: 'ok',
            output: '5',
            value: 5,
            logs: ['2026-12-08'],
            elapsedMs: 2,
            mutatedPaths: [],
          };
        }
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createPlatformTransport('linux'));
    render(<App client={client} />);

    const view = await openExtensionsView();
    await waitFor(() => {
      expect(within(view).getByText('VM: Luau 0.748')).toBeInTheDocument();
    });

    // Click "Otwórz widok na żywo" on Siłownia
    const gymRow = view.querySelector(
      '[data-extension-id="silownia"], [data-extension-id="ext-gym"]',
    ) as HTMLElement;
    expect(gymRow).not.toBeNull();
    fireEvent.click(within(gymRow).getByRole('button', { name: 'Otwórz widok na żywo' }));

    const livePanel = await within(view).findByTestId('extensions-live-panel');
    await waitFor(() => {
      expect(within(livePanel).getByText('100 kg 3×5')).toBeInTheDocument();
    });

    // Dispatch "+ seria" action -> updates count to 4×5 and shows toast
    fireEvent.click(within(livePanel).getByRole('button', { name: '+ seria' }));
    await waitFor(() => {
      expect(within(livePanel).getByText('100 kg 4×5')).toBeInTheDocument();
    });
    expect(invoke).toHaveBeenCalledWith(
      'ext_vm_dispatch_action',
      expect.objectContaining({ extensionId: 'silownia', viewId: 'today', actionId: 'addSet' }),
      undefined,
    );

    // Open offline Exercise Encyclopedia drawer
    fireEvent.click(within(livePanel).getByRole('button', { name: 'Encyklopedia ćwiczeń' }));
    const drawer = await within(livePanel).findByTestId('exercise-encyclopedia-drawer');
    await waitFor(() => {
      expect(within(drawer).getByText('Przysiad ze sztangą')).toBeInTheDocument();
    });

    // Expand Polish step-by-step instructions
    fireEvent.click(within(drawer).getByRole('button', { name: 'Instrukcja (2 kroków)' }));
    expect(
      within(drawer).getByText('Ustaw sztangę na górnej części pleców.'),
    ).toBeInTheDocument();

    // Add exercise directly to today's workout
    fireEvent.click(within(drawer).getByRole('button', { name: 'Dodaj do dziś' }));
    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'ext_vm_dispatch_action',
        expect.objectContaining({
          extensionId: 'silownia',
          viewId: 'catalog',
          actionId: 'addToToday',
          payload: { id: 'back-squat' },
        }),
        undefined,
      );
    });

    // Switch to Luau Console tab and evaluate a snippet via Ctrl+Enter
    fireEvent.click(within(view).getByRole('tab', { name: 'Konsola Luau' }));
    const consolePanel = await within(view).findByTestId('luau-console-panel');
    const editor = within(consolePanel).getByTestId('luau-console-editor');
    fireEvent.change(editor, { target: { value: 'print(brulion.today())\nreturn #brulion.pages()' } });
    fireEvent.keyDown(editor, { key: 'Enter', ctrlKey: true });

    const history = await within(consolePanel).findByTestId('luau-console-history');
    expect(within(history).getByText('2026-12-08')).toBeInTheDocument();
    expect(within(history).getByText('5')).toBeInTheDocument();

    // Evaluate invalid code and verify structured error display
    fireEvent.change(editor, { target: { value: 'bad_syntax = ' } });
    fireEvent.click(within(consolePanel).getByRole('button', { name: 'Uruchom (Ctrl+Enter)' }));
    await waitFor(() => {
      expect(within(history).getByText('console:1: Expected identifier')).toBeInTheDocument();
    });
  });

  it('ExtensionViewRenderer renders complex nodes safely with zero raw HTML injection', () => {
    const onAction = vi.fn();
    const onOpenView = vi.fn();
    const onRunCommand = vi.fn();
    const onOpenPage = vi.fn();

    const root: ExtNodeDto = {
      type: 'stack',
      children: [
        {
          type: 'markdown',
          text: '**Bold** <img src=x onerror=alert(1)> [[Przysiad]]',
          size: 'normal',
          center: false,
          muted: false,
        },
        {
          type: 'progress',
          label: 'Cel 75%',
          value: 75,
          max: 100,
          tone: 'success',
        },
        {
          type: 'table',
          columns: ['Ćwiczenie', '1RM'],
          rows: [['Przysiad', '120 kg']],
        },
        {
          type: 'input',
          label: 'Pomiar',
          value: '82,5',
          placeholder: 'np. 82,5 kg',
          submit: 'Zapisz',
          multiline: false,
          keep: true,
          actionId: 'add',
          payload: {},
        },
      ],
    };

    const { container } = render(
      <ExtensionViewRenderer
        node={root}
        onAction={onAction}
        onOpenView={onOpenView}
        onRunCommand={onRunCommand}
        onOpenPage={onOpenPage}
      />,
    );

    // Raw HTML tags must NEVER be injected into the DOM
    expect(container.querySelector('img')).toBeNull();
    expect(screen.getByText(/<img src=x onerror=alert\(1\)>/)).toBeInTheDocument();
    expect(screen.getByRole('progressbar')).toHaveAttribute('aria-valuenow', '75');
    expect(screen.getByText('120 kg')).toBeInTheDocument();

    // Wikilink opens page
    fireEvent.click(screen.getByRole('button', { name: 'Przysiad' }));
    expect(onOpenPage).toHaveBeenCalledWith('Przysiad');

    // Input submits controlled value
    const input = screen.getByLabelText('Pomiar');
    fireEvent.change(input, { target: { value: '83,0 kg' } });
    fireEvent.click(screen.getByRole('button', { name: 'Zapisz' }));
    expect(onAction).toHaveBeenCalledWith(
      'add',
      { value: '83,0 kg' },
      expect.any(Object),
    );
  });
});
