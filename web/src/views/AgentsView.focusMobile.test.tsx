import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { resetOverlayStackForTests } from '@/shell/overlayStack';
import { useAppStore } from '@/store/appStore';
import { readStylesheet } from '@/test/stylesheets';
import { AgentsView } from './AgentsView';

/** The declarations of every rule in `css` whose selector list holds exactly `selector`. */
function declarationsOf(css: string, selector: string): string {
  const plain = css.replace(/\/\*[\s\S]*?\*\//g, '');
  const found: string[] = [];
  for (const match of plain.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    const selectors = match[1]!.split(',').map((part) => part.trim().replace(/\s+/g, ' '));
    if (selectors.includes(selector)) found.push(match[2]!);
  }
  return found.join('\n');
}

function composer(): HTMLElement {
  return screen.getByTestId('chat-composer-input');
}

function installMockTauri(handler: (cmd: string, args: Record<string, unknown>) => unknown) {
  let cbId = 1;
  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    if (cmd === 'plugin:event|listen') return cbId++;
    return handler(cmd, args);
  });
  window.__TAURI_INTERNALS__ = {
    invoke,
    convertFileSrc: vi.fn((p: string) => `asset://localhost/${encodeURIComponent(p)}`),
    transformCallback: vi.fn(() => cbId++),
    unregisterCallback: vi.fn(),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: vi.fn() };
  return { invoke };
}

function dialogCalls(invoke: { mock: { calls: unknown[][] } }): unknown[][] {
  return invoke.mock.calls.filter((call) => call[0] === 'plugin:dialog|open');
}

function tauriStub(cmd: string): unknown {
  switch (cmd) {
    case 'acp_discover_agents':
      return { agents: [] };
    case 'acp_agents_manage':
      return { agents: [], customAgents: [] };
    case 'acp_remote_overview':
      return { devices: [] };
    case 'secret_drop_list_or_discard':
      return { drops: [], discardedCount: 0 };
    case 'agent_limits_status':
      return { accounts: [] };
    case 'code_projects_list':
      return [];
    case 'plugin:dialog|open':
      return null;
    default:
      return {};
  }
}

function createTauriMockTransport(): RpcTransport {
  const base = createMockTransport({ language: 'en', platform: 'linux' });
  return {
    kind: 'tauri',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      const res = await base.call(method, params);
      if (method === 'agents.list') {
        return { ...(res as RpcResult<'agents.list'>), devices: [] } as RpcResult<M>;
      }
      return res;
    },
    subscribe: base.subscribe.bind(base),
  };
}

describe('AgentsView: composer focus, rename selection and the mobile threads sheet', () => {
  beforeEach(async () => {
    window.localStorage.clear();
    delete document.documentElement.dataset.mobileShell;
    resetOverlayStackForTests();
    await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport({ language: 'en' })));
  });

  afterEach(() => {
    cleanup();
    resetOverlayStackForTests();
    useAppStore.getState().dispose();
    delete window.__TAURI_INTERNALS__;
    delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
      .__TAURI_EVENT_PLUGIN_INTERNALS__;
    delete document.documentElement.dataset.mobileShell;
    vi.restoreAllMocks();
  });

  describe('a new thread focuses the composer', () => {
    it('after "+ New project thread" of a registered project', async () => {
      render(<AgentsView />);
      const before = useAppStore.getState().agentThreads.length;
      const button = await screen.findByTestId('agents-project-new-thread-proj-brulion');
      button.focus();
      fireEvent.click(button);

      await waitFor(() => {
        expect(useAppStore.getState().agentThreads.length).toBe(before + 1);
      });
      await waitFor(() => expect(document.activeElement).toBe(composer()));
    });

    it('after the sidebar "+ New thread" of the Notes section', async () => {
      render(<AgentsView />);
      const before = useAppStore.getState().agentThreads.length;
      const button = screen.getByTestId('agents-sidebar-new-thread-btn');
      button.focus();
      fireEvent.click(button);

      await waitFor(() => {
        expect(useAppStore.getState().agentThreads.length).toBe(before + 1);
      });
      await waitFor(() => expect(document.activeElement).toBe(composer()));
    });

    it('does not pull the focus out of a dialog opened meanwhile', async () => {
      render(<AgentsView />);
      const before = useAppStore.getState().agentThreads.length;
      fireEvent.click(await screen.findByTestId('agents-project-new-thread-proj-brulion'));
      fireEvent.click(screen.getByTestId('agents-sidebar-acp-manager-btn'));
      const modal = await screen.findByTestId('acp-agents-manager-modal');
      await waitFor(() => {
        expect(useAppStore.getState().agentThreads.length).toBe(before + 1);
      });
      expect(modal.contains(document.activeElement)).toBe(true);
    });
  });

  describe('"+ New project thread" with no registered project', () => {
    it('opens the add-project flow instead of creating a thread under a pseudo-project "Notes"', async () => {
      const { invoke } = installMockTauri(tauriStub);
      await act(async () => {
        await useAppStore.getState().bootstrap(new BrulionClient(createTauriMockTransport()));
      });
      // A fresh notebook: no project registered, no thread to continue in.
      useAppStore.setState({ agentThreads: [], activeThreadId: null });
      render(<AgentsView />);
      const threadsBefore = useAppStore.getState().agentThreads.map((th) => th.id);
      const sendSpy = vi.spyOn(useAppStore.getState(), 'sendAgentMessage');

      fireEvent.click(await screen.findByTestId('agents-new-project-thread-btn'));

      await waitFor(() => expect(dialogCalls(invoke)).toHaveLength(1));
      expect(dialogCalls(invoke)[0]![1]).toMatchObject({ options: { directory: true } });
      expect(sendSpy).not.toHaveBeenCalled();
      expect(useAppStore.getState().agentThreads.map((th) => th.id)).toEqual(threadsBefore);
    });

    it('does the same from the phone sheet and closes the sheet', async () => {
      const { invoke } = installMockTauri(tauriStub);
      await act(async () => {
        await useAppStore.getState().bootstrap(new BrulionClient(createTauriMockTransport()));
      });
      useAppStore.setState({ agentThreads: [], activeThreadId: null });
      render(<AgentsView compact />);
      const threadsBefore = useAppStore.getState().agentThreads.map((th) => th.id);
      fireEvent.click(await screen.findByTestId('agents-mobile-threads-btn'));
      const sheet = await screen.findByTestId('agents-mobile-threads-sheet');
      fireEvent.click(within(sheet).getByTestId('agents-mobile-new-project-thread-btn'));

      await waitFor(() => expect(dialogCalls(invoke)).toHaveLength(1));
      expect(screen.queryByTestId('agents-mobile-threads-sheet')).toBeNull();
      expect(useAppStore.getState().agentThreads.map((th) => th.id)).toEqual(threadsBefore);
    });
  });

  describe('thread rename', () => {
    it('selects the whole title when the input opens, so typing replaces it (Polish diacritics)', async () => {
      render(<AgentsView />);
      const row = screen.getAllByTestId(/^agents-thread-row-/)[0]!;
      fireEvent.click(within(row).getByTestId('thread-rename'));

      const input = (await screen.findByTestId('thread-rename-input')) as HTMLInputElement;
      expect(document.activeElement).toBe(input);
      expect(input.value.length).toBeGreaterThan(0);
      expect(input.selectionStart).toBe(0);
      expect(input.selectionEnd).toBe(input.value.length);

      // What typing does with a selection: replace it.
      input.setRangeText('Zażółć gęślą jaźń', input.selectionStart!, input.selectionEnd!, 'end');
      fireEvent.change(input, { target: { value: input.value } });
      expect(input.value).toBe('Zażółć gęślą jaźń');
    });

    it('selects the title of the header rename (double-click on the breadcrumb) too', async () => {
      render(<AgentsView />);
      fireEvent.doubleClick(await screen.findByText('Mapowanie tokenów Nocny 2 do zmiennych CSS', {
        selector: '.agents-unified-crumbs__title',
      }));
      const input = (await screen.findByTestId('agents-header-rename-input')) as HTMLInputElement;
      expect(document.activeElement).toBe(input);
      expect(input.selectionStart).toBe(0);
      expect(input.selectionEnd).toBe(input.value.length);
    });

    it('selects the title when F2 starts the rename from the keyboard', async () => {
      render(<AgentsView />);
      const row = screen.getAllByTestId(/^agents-thread-row-/)[0]!;
      row.focus();
      fireEvent.keyDown(row, { key: 'F2' });

      const input = (await screen.findByTestId('thread-rename-input')) as HTMLInputElement;
      expect(input.selectionStart).toBe(0);
      expect(input.selectionEnd).toBe(input.value.length);
    });
  });

  describe('mobile threads sheet', () => {
    async function openSheet() {
      document.documentElement.dataset.mobileShell = 'true';
      render(<AgentsView compact />);
      const trigger = await screen.findByTestId('agents-mobile-threads-btn');
      trigger.focus();
      fireEvent.click(trigger);
      const sheet = await screen.findByTestId('agents-mobile-threads-sheet');
      return { trigger, sheet };
    }

    it('moves the focus into the sheet on open', async () => {
      const { sheet } = await openSheet();
      expect(sheet.contains(document.activeElement)).toBe(true);
    });

    it('gives the focus back to the opener when the close button closes it', async () => {
      const { trigger, sheet } = await openSheet();
      within(sheet).getByTestId('agents-mobile-search').focus();
      fireEvent.click(within(sheet).getByTestId('agents-mobile-threads-close'));
      expect(screen.queryByTestId('agents-mobile-threads-sheet')).toBeNull();
      expect(document.activeElement).toBe(trigger);
    });

    it('gives the focus back to the opener on Escape', async () => {
      const { trigger, sheet } = await openSheet();
      within(sheet).getByTestId('agents-mobile-search').focus();
      fireEvent.keyDown(document.activeElement ?? document.body, { key: 'Escape' });
      await waitFor(() => expect(screen.queryByTestId('agents-mobile-threads-sheet')).toBeNull());
      expect(document.activeElement).toBe(trigger);
    });

    it('gives the focus back to the opener when the scrim is pressed', async () => {
      const { trigger, sheet } = await openSheet();
      within(sheet).getByTestId('agents-mobile-search').focus();
      fireEvent.mouseDown(sheet.parentElement!);
      expect(screen.queryByTestId('agents-mobile-threads-sheet')).toBeNull();
      expect(document.activeElement).toBe(trigger);
    });

    it('gives the focus back to the opener when the close button closes it, even in WebKit (no focus on click)', async () => {
      document.documentElement.dataset.mobileShell = 'true';
      render(<AgentsView compact />);
      const trigger = await screen.findByTestId('agents-mobile-threads-btn');
      // WebKit does not focus a button on click: the opener is not the active element.
      (document.activeElement as HTMLElement | null)?.blur();
      fireEvent.click(trigger);
      const sheet = await screen.findByTestId('agents-mobile-threads-sheet');
      within(sheet).getByTestId('agents-mobile-search').focus();
      fireEvent.click(within(sheet).getByTestId('agents-mobile-threads-close'));
      expect(document.activeElement).toBe(trigger);
    });

    it('focuses the composer of a thread created from the sheet', async () => {
      const { sheet } = await openSheet();
      const before = useAppStore.getState().agentThreads.length;
      fireEvent.click(within(sheet).getByTestId('agents-mobile-new-scratch-thread-btn'));
      await waitFor(() => {
        expect(useAppStore.getState().agentThreads.length).toBe(before + 1);
      });
      await waitFor(() => expect(document.activeElement).toBe(composer()));
    });

    it('keeps Tab inside the sheet: from its last control it wraps to the first', async () => {
      // jsdom has no layout: every attached element counts as shown (`offsetParent`).
      const original = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'offsetParent');
      Object.defineProperty(HTMLElement.prototype, 'offsetParent', {
        configurable: true,
        get() {
          return (this as HTMLElement).parentNode;
        },
      });
      try {
        const { sheet } = await openSheet();
        const focusables = Array.from(
          sheet.querySelectorAll<HTMLElement>('button:not([disabled]), input:not([disabled])'),
        );
        const last = focusables[focusables.length - 1]!;
        last.focus();
        const event = new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true });
        window.dispatchEvent(event);
        expect(event.defaultPrevented).toBe(true);
        expect(document.activeElement).toBe(focusables[0]);
      } finally {
        if (original) Object.defineProperty(HTMLElement.prototype, 'offsetParent', original);
        else delete (HTMLElement.prototype as { offsetParent?: unknown }).offsetParent;
      }
    });

    it('keeps every control of the sheet at the touch target on the phone shell', () => {
      const css = readStylesheet('android-mobile.css');
      const shell = ":root[data-mobile-shell='true'] .agents-mobile-threads-sheet";
      for (const selector of [
        `${shell} .agents-unified-new-row`,
        `${shell} .t3-sidebar-search`,
        `${shell} .t3-sidebar-search__input`,
        `${shell} .t3-sidebar-search__clear`,
        `${shell} .agents-unified-project-row`,
        `${shell} .agents-thread-row`,
      ]) {
        const declarations = declarationsOf(css, selector);
        expect(declarations, selector).toMatch(/min-height:\s*var\(--brulion-touch-target\)/);
      }
    });
  });
});
