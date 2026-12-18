import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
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
import { PageWindowShell } from './PageWindowShell';
import { buildSuggestedVaultPath } from './VaultSwitcherModal';

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

describe('Responsive AppShell', () => {
  afterEach(() => {
    delete window.__TAURI_INTERNALS__;
    delete window.__BRULION_WASM__;
    window.localStorage.clear();
    useAppStore.getState().dispose();
  });
  it('renders desktop shell chrome, keeps rail narrow on focus, toggles inspector (Ctrl+\\) and focus mode (F8)', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);

    await screen.findByTestId('journal-view');

    const rail = screen.getByTestId('desktop-rail');
    expect(screen.getByTestId('page-tree')).toBeInTheDocument();
    expect(screen.getByTestId('tab-strip')).toBeInTheDocument();
    expect(screen.getByTestId('inspector')).toBeInTheDocument();
    expect(screen.getByTestId('status-bar')).toBeInTheDocument();

    // Rail expands on pointer hover, NOT on keyboard focus
    const tasksNavBtn = screen.getByRole('button', { name: 'Zadania' });
    fireEvent.focus(tasksNavBtn);
    expect(rail).toHaveAttribute('data-expanded', 'false');
    expect(screen.getByRole('tooltip')).toHaveTextContent('Zadania');

    fireEvent.pointerEnter(rail);
    expect(rail).toHaveAttribute('data-expanded', 'true');
    fireEvent.pointerLeave(rail);
    expect(rail).toHaveAttribute('data-expanded', 'false');

    // Toggle inspector via Ctrl+\
    fireEvent.keyDown(window, { key: '\\', ctrlKey: true });
    expect(screen.queryByTestId('inspector')).not.toBeInTheDocument();
    fireEvent.keyDown(window, { key: '\\', ctrlKey: true });
    expect(screen.getByTestId('inspector')).toBeInTheDocument();

    // Switch destination to Tasks via rail
    fireEvent.click(tasksNavBtn);
    await screen.findByTestId('tasks-view');

    // Focus mode via F8 hides chrome and exits with Escape
    fireEvent.keyDown(window, { key: 'F8' });
    expect(screen.getByTestId('app-shell')).toHaveAttribute('data-focus-mode', 'true');
    expect(screen.queryByTestId('desktop-rail')).not.toBeInTheDocument();
    expect(screen.queryByTestId('status-bar')).not.toBeInTheDocument();

    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.getByTestId('app-shell')).toHaveAttribute('data-focus-mode', 'false');
    expect(screen.getByTestId('desktop-rail')).toBeInTheDocument();
  });

  it('switches tabs cleanly and hides page tree in Settings (two-column Settings rule)', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);

    await screen.findByTestId('journal-view');

    // Second seeded tab is "Nocny 2 — założenia"
    const tabStrip = screen.getByTestId('tab-strip');
    fireEvent.click(within(tabStrip).getByRole('button', { name: 'Nocny 2 — założenia' }));
    await screen.findByTestId('page-view');

    // Navigating to Settings hides the desktop Page Tree so there are not two side columns
    fireEvent.click(screen.getByRole('button', { name: 'Ustawienia' }));
    await screen.findByTestId('settings-view');
    expect(screen.queryByTestId('page-tree')).not.toBeInTheDocument();
  });

  it('renders phone layout (<600px) with App Bar, floating 4-destination Pill, Left Drawer, and Right Inspector Drawer', async () => {
    setViewportWidth(390);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);

    await screen.findByTestId('journal-view');

    expect(screen.getByTestId('mobile-appbar')).toBeInTheDocument();
    const pill = screen.getByTestId('mobile-pill');
    expect(pill).toBeInTheDocument();
    expect(pill.querySelectorAll('button')).toHaveLength(4);
    expect(screen.queryByTestId('desktop-rail')).not.toBeInTheDocument();
    expect(screen.queryByTestId('status-bar')).not.toBeInTheDocument();

    // Open single-column Left Drawer and navigate to Calendar
    fireEvent.click(screen.getByRole('button', { name: 'Otwórz menu nawigacji' }));
    expect(screen.getByTestId('mobile-drawer')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Kalendarz' }));

    await screen.findByTestId('calendar-view');
    await waitFor(() => {
      expect(screen.queryByTestId('mobile-drawer')).not.toBeInTheDocument();
    });

    // Open Right Inspector Drawer
    const inspectorTriggers = screen.getAllByRole('button', { name: 'Otwórz inspektor' });
    fireEvent.click(inspectorTriggers[0]!);
    expect(screen.getByTestId('mobile-inspector')).toBeInTheDocument();
  });

  it('shows a readable error message (never [object Object]) with a Retry button that re-runs bootstrap', async () => {
    setViewportWidth(1280);
    const baseTransport = createMockTransport();
    let bootstrapAttempts = 0;

    const flakyTransport: RpcTransport = {
      kind: 'mock',
      async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        if (method === 'app.bootstrap') {
          bootstrapAttempts += 1;
          if (bootstrapAttempts === 1) {
            throw {
              code: 'vault_not_open',
              message: 'No vault is currently open',
            };
          }
        }
        return baseTransport.call(method, params);
      },
      subscribe(listener) {
        return baseTransport.subscribe(listener);
      },
    };

    const client = new BrulionClient(flakyTransport);
    render(<App client={client} />);

    const errorScreen = await screen.findByTestId('app-shell-error');
    expect(errorScreen).toHaveTextContent('No vault is currently open');
    expect(errorScreen).not.toHaveTextContent('[object Object]');

    const retryBtn = screen.getByTestId('app-shell-retry-btn');
    fireEvent.click(retryBtn);

    await screen.findByTestId('journal-view');
    expect(bootstrapAttempts).toBe(2);
    expect(screen.queryByTestId('app-shell-error')).not.toBeInTheDocument();
  });

  it('derives VaultSwitcherModal suggested paths from active vault parent dir and shows error toasts on failure', async () => {
    expect(buildSuggestedVaultPath('/storage/emulated/0/Brulion', 'projekty')).toBe(
      '/storage/emulated/0/projekty',
    );
    expect(
      buildSuggestedVaultPath('/data/user/0/io.github.januszbit.brulion/files/vault', 'notes'),
    ).toBe('/data/user/0/io.github.januszbit.brulion/files/notes');
    expect(buildSuggestedVaultPath('C:\\Users\\jan\\Brulion', 'work')).toBe('C:/Users/jan/work');
    expect(buildSuggestedVaultPath('~/Brulion', 'projekty-2027')).toBe('~/Brulion/projekty-2027');

    setViewportWidth(1280);
    const baseTransport = createMockTransport();
    const failingVaultTransport: RpcTransport = {
      kind: 'mock',
      async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        if (method === 'app.bootstrap') {
          const boot = await baseTransport.call('app.bootstrap', {});
          return {
            ...boot,
            vaultPath: '/storage/emulated/0/Brulion',
          } as RpcResult<M>;
        }
        if (method === 'vault.create') {
          throw {
            code: 'io_error',
            message: 'Permission denied creating vault folder',
          };
        }
        return baseTransport.call(method, params);
      },
      subscribe(listener) {
        return baseTransport.subscribe(listener);
      },
    };

    const client = new BrulionClient(failingVaultTransport);
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(screen.getByTestId('pagetree-vault-btn'));
    const modal = await screen.findByTestId('vault-switcher-modal');
    const nameInput = within(modal).getByLabelText('Nazwa brulionu');
    const pathInput = within(modal).getByLabelText('Ścieżka folderu');

    fireEvent.change(nameInput, { target: { value: 'Notatki Android' } });
    expect(pathInput).toHaveValue('/storage/emulated/0/notatki-android');

    fireEvent.submit(within(modal).getByTestId('vault-create-form'));

    await waitFor(() => {
      expect(screen.getByText('Permission denied creating vault folder')).toBeInTheDocument();
    });
    expect(screen.queryByText('[object Object]')).not.toBeInTheDocument();
  });

  it('hydrates aiConfig on Tauri startup without flashing unconfigured state in WritingDialog or ChatSidePane', async () => {
    setViewportWidth(1280);
    let resolveAiConfig!: (value: unknown) => void;
    const aiConfigPromise = new Promise((resolve) => {
      resolveAiConfig = resolve;
    });

    const invoke = vi.fn(async (cmd: string) => {
      if (cmd === 'ai_get_config') {
        return aiConfigPromise;
      }
      return undefined;
    });
    window.__TAURI_INTERNALS__ = {
      invoke,
      transformCallback: vi.fn(() => 0),
    };

    const base = createMockTransport({ language: 'en' });
    const tauriTransport: RpcTransport = {
      kind: 'tauri',
      call: (method, params) => base.call(method, params),
      subscribe: (listener) => base.subscribe(listener),
    };
    const client = new BrulionClient(tauriTransport);

    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    // Open both WritingDialog and a fresh ChatSidePane thread BEFORE ai_get_config resolves
    act(() => {
      useAppStore.getState().openWritingDialog({
        blockId: 'blk-loading',
        sourceText: 'Zażółć gęślą jaźń',
        scope: 'block',
      });
      useAppStore.getState().setChatSidePaneOpen(true);
    });

    expect(await screen.findByTestId('writing-dialog')).toBeInTheDocument();
    expect(screen.getByTestId('writing-config-loading')).toBeInTheDocument();
    expect(screen.queryByTestId('writing-not-configured')).not.toBeInTheDocument();

    expect(await screen.findByTestId('chat-pane')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('chat-pane-new'));
    expect(screen.getByTestId('chat-pane-config-loading')).toBeInTheDocument();
    expect(screen.queryByTestId('chat-pane-open-settings')).not.toBeInTheDocument();

    // Resolve ai_get_config with Local GGUF provider (no API key, no baseUrl)
    await act(async () => {
      resolveAiConfig({
        provider: 'local',
        baseUrl: '',
        model: '',
        hasApiKey: false,
        systemPrompt: '',
        effectiveModel: 'qwen2.5-3b-instruct-q4',
        localModelId: 'qwen2.5-3b-instruct-q4',
      });
      await aiConfigPromise;
    });

    await waitFor(() => {
      expect(screen.queryByTestId('writing-config-loading')).not.toBeInTheDocument();
      expect(screen.getByTestId('writing-preset-shorter')).toBeInTheDocument();
    });
    expect(screen.queryByTestId('writing-not-configured')).not.toBeInTheDocument();
    expect(screen.queryByTestId('chat-pane-config-loading')).not.toBeInTheDocument();
    expect(screen.queryByTestId('chat-pane-open-settings')).not.toBeInTheDocument();
    expect(invoke).toHaveBeenCalledWith('ai_get_config', {}, undefined);
  });

  it('hydrates aiConfig on WASM startup so WritingDialog and ChatSidePane see configured provider immediately', async () => {
    setViewportWidth(1280);
    window.localStorage.setItem(
      'brulion:browser-ai-cfg',
      JSON.stringify({
        provider: 'openai',
        baseUrl: 'http://127.0.0.1:11434/v1',
        model: 'llama3.2',
        hasApiKey: false,
        systemPrompt: '',
        effectiveModel: 'llama3.2',
      }),
    );
    window.__BRULION_WASM__ = {
      rpc: () => '{}',
      subscribe: () => () => {},
    };

    const base = createMockTransport({ language: 'en' });
    const wasmTransport: RpcTransport = {
      kind: 'wasm',
      call: (method, params) => base.call(method, params),
      subscribe: (listener) => base.subscribe(listener),
    };
    const client = new BrulionClient(wasmTransport);

    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    await waitFor(() => {
      expect(useAppStore.getState().aiConfig.provider).toBe('openai');
      expect(useAppStore.getState().aiConfig.baseUrl).toBe('http://127.0.0.1:11434/v1');
    });

    act(() => {
      useAppStore.getState().openWritingDialog({
        blockId: 'blk-wasm',
        sourceText: 'Zażółć gęślą jaźń',
        scope: 'block',
      });
      useAppStore.getState().setChatSidePaneOpen(true);
    });

    expect(await screen.findByTestId('writing-dialog')).toBeInTheDocument();
    expect(screen.getByTestId('writing-preset-shorter')).toBeInTheDocument();
    expect(screen.queryByTestId('writing-not-configured')).not.toBeInTheDocument();
    expect(await screen.findByTestId('chat-pane')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('chat-pane-new'));
    expect(screen.queryByTestId('chat-pane-open-settings')).not.toBeInTheDocument();
  });

  it('mounts WritingDialog at shell level for JournalView, split panes, and PageWindowShell and closes on navigate', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    const main = render(<App client={client} />);
    await screen.findByTestId('journal-view');
    expect(screen.queryByTestId('page-view')).not.toBeInTheDocument();

    act(() => {
      useAppStore.getState().setAiConfig({
        provider: 'local',
        baseUrl: '',
        model: '',
        hasApiKey: false,
        systemPrompt: '',
        effectiveModel: 'qwen2.5-3b-instruct-q4',
        localModelId: 'qwen2.5-3b-instruct-q4',
      });
      useAppStore.getState().openWritingDialog({
        blockId: 'blk-journal-pl',
        sourceText: 'Zażółć gęślą jaźń',
        scope: 'block',
      });
    });

    // Opens immediately while still on JournalView
    expect(screen.getAllByTestId('writing-dialog')).toHaveLength(1);
    expect(screen.getByTestId('writing-preset-shorter')).toBeInTheDocument();

    // Calling navigate(...) closes the open WritingDialog
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'tasks' });
    });
    expect(screen.queryByTestId('writing-dialog')).not.toBeInTheDocument();
    expect(useAppStore.getState().writingDialog).toBeNull();

    // Opening a split pane alongside a page renders exactly one shell-level WritingDialog
    const pages = useAppStore.getState().tree?.folders.flatMap((f) => f.pages) ?? [];
    expect(pages.length).toBeGreaterThanOrEqual(2);
    await act(async () => {
      await useAppStore.getState().openPage(pages[0]!.id);
      await useAppStore.getState().openInSplitPane(pages[1]!.id);
    });
    expect(screen.getByTestId('page-view')).toBeInTheDocument();
    expect(screen.getByTestId('split-view-pane')).toBeInTheDocument();

    act(() => {
      useAppStore.getState().openWritingDialog({
        blockId: 'blk-split-pl',
        sourceText: 'Zażółć gęślą jaźń',
        scope: 'selection',
      });
    });
    expect(screen.getAllByTestId('writing-dialog')).toHaveLength(1);

    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'journal' });
    });
    expect(screen.queryByTestId('writing-dialog')).not.toBeInTheDocument();

    // Standalone PageWindowShell also mounts WritingDialog at shell level (portaled to document.body)
    main.unmount();
    const pageId = pages[0]!.id;
    const standalone = render(<PageWindowShell initialPageId={pageId} />);
    await waitFor(() => {
      expect(within(standalone.container).getByTestId('page-window-shell')).toBeInTheDocument();
    });
    act(() => {
      useAppStore.getState().openWritingDialog({
        blockId: 'blk-standalone-pl',
        sourceText: 'Zażółć gęślą jaźń',
        scope: 'block',
      });
    });
    expect(screen.getByTestId('writing-dialog')).toBeInTheDocument();
    standalone.unmount();
  });
});
