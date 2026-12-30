import { act, cleanup, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport, type RpcTransport, type ShellEvent } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import ipcUiCommands from './ipcUiCommands.json';
import { forgetHandledDeepLinks, forgetHandledIpcActions } from './useNativeAppEvents';

const eventInternals = window as unknown as {
  __TAURI_EVENT_PLUGIN_INTERNALS__?: { unregisterListener: (event: string, eventId: number) => void };
};

const EVENTS = [
  'brulion://ipc-ui-request',
  'brulion://ipc-action',
  'brulion://deep-link',
  'brulion://tray-action',
] as const;

function nativeSide() {
  const handlers = new Map<number, (event: { payload: unknown }) => void>();
  const listening = new Map<number, { event: string; handler: number }>();
  const keptActions: unknown[] = [];
  let actionSeq = 0;
  let nextId = 1;

  const emit = (event: string, payload: unknown) => {
    for (const listener of listening.values()) {
      if (listener.event === event) {
        handlers.get(listener.handler)?.({ payload });
      }
    }
  };

  window.__TAURI_INTERNALS__ = {
    invoke: vi.fn(async (command: string, args: Record<string, unknown> = {}) => {
      switch (command) {
        case 'plugin:event|listen': {
          const id = nextId++;
          listening.set(id, { event: String(args.event), handler: Number(args.handler) });
          return id;
        }
        case 'plugin:event|unlisten':
          listening.delete(Number(args.eventId));
          return undefined;
        case 'desktop_get_settings':
          return { checkUpdates: false, onboardingCompleted: true };
        case 'desktop_take_pending_deep_links':
          return [];
        case 'ipc_take_pending_actions':
          return keptActions.splice(0);
        default:
          return undefined;
      }
    }),
    transformCallback: vi.fn((handler: (event: { payload: unknown }) => void) => {
      const id = nextId++;
      handlers.set(id, handler);
      return id;
    }),
  };
  eventInternals.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: vi.fn() };

  return {
    listeners: (event: string) => [...listening.values()].filter((l) => l.event === event).length,
    emit,
    action: (payload: Record<string, unknown>) => {
      actionSeq += 1;
      const numbered = { ...payload, seq: actionSeq };
      keptActions.push(numbered);
      emit('brulion://ipc-action', numbered);
    },
  };
}

describe('IPC remote-control parity (settings.changed language, navigate extension, open line/heading, search query)', () => {
  beforeEach(() => {
    localStorage.clear();
    document.documentElement.lang = 'pl';
    useAppStore.getState().dispose();
    forgetHandledDeepLinks();
    forgetHandledIpcActions();
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
    delete window.__TAURI_INTERNALS__;
    delete eventInternals.__TAURI_EVENT_PLUGIN_INTERNALS__;
    useAppStore.getState().dispose();
    localStorage.clear();
  });

  async function mountDesktopShell() {
    const native = nativeSide();
    const base = createMockTransport({ language: 'pl' });
    const listeners = new Set<(event: ShellEvent) => void>();
    const transport: RpcTransport = {
      kind: 'mock',
      call: (method, params) => base.call(method, params),
      subscribe(listener) {
        listeners.add(listener);
        const unsub = base.subscribe(listener);
        return () => {
          listeners.delete(listener);
          unsub();
        };
      },
    };
    const emitShellEvent = (ev: ShellEvent) => {
      act(() => {
        for (const l of listeners) l(ev);
      });
    };

    render(<App client={new BrulionClient(transport)} />);
    await screen.findByTestId('app-shell');
    act(() => useAppStore.setState({ platform: 'linux' }));
    await waitFor(() => {
      for (const event of EVENTS) {
        expect(native.listeners(event)).toBe(1);
      }
    });
    return { native, emitShellEvent };
  }

  it('updates state.language and document.documentElement.lang live on settings.changed', async () => {
    const { emitShellEvent } = await mountDesktopShell();
    expect(useAppStore.getState().language).toBe('pl');
    expect(document.documentElement.lang).toBe('pl');

    const current = useAppStore.getState().settings!;
    const prevWidgetRev = useAppStore.getState().widgetRevision;

    emitShellEvent({
      type: 'settings.changed',
      settings: { ...current, language: 'en', density: 'compact' },
    });

    await waitFor(() => {
      expect(useAppStore.getState().language).toBe('en');
      expect(document.documentElement.lang).toBe('en');
      expect(useAppStore.getState().density).toBe('compact');
      expect(useAppStore.getState().widgetRevision).toBeGreaterThan(prevWidgetRev);
    });

    emitShellEvent({
      type: 'settings.changed',
      settings: { ...current, language: 'de' },
    });

    await waitFor(() => {
      expect(useAppStore.getState().language).toBe('de');
      expect(document.documentElement.lang).toBe('de');
    });
  });

  it('handles IPC navigate to destination=extension with extensionId and viewId', async () => {
    const { native } = await mountDesktopShell();

    act(() => {
      native.action({
        action: 'navigate',
        destination: 'extension',
        side: false,
        target: {
          destination: 'extension',
          extensionId: 'silownia',
          viewId: 'progress',
        },
      });
    });

    await waitFor(() => {
      const state = useAppStore.getState();
      expect(state.activeDestination).toBe('extension');
      expect(state.activeExtensionId).toBe('silownia');
      expect(state.activeExtensionViewId).toBe('progress');
    });
  });

  it('handles IPC open with line and heading (including Polish diacritics)', async () => {
    const { native } = await mountDesktopShell();

    await act(async () => {
      await useAppStore.getState().createPage('Zażółć gęślą jaźń');
    });
    const created = useAppStore
      .getState()
      .tree?.folders.flatMap((folder) => folder.pages)
      .find((page) => page.title === 'Zażółć gęślą jaźń');
    expect(created).toBeTruthy();

    // 1. IPC open with line sets pendingJumpLine.
    act(() => {
      native.action({
        action: 'open',
        id: created!.id,
        path: created!.id,
        side: false,
        target: {
          destination: 'page',
          pageId: created!.id,
          line: 17,
        },
      });
    });

    await waitFor(() => {
      const state = useAppStore.getState();
      expect(state.activeDestination).toBe('page');
      expect(state.activePageId).toBe(created!.id);
      expect(state.pendingJumpLine).toEqual({ pageId: created!.id, line: 17 });
    });

    // 2. IPC open with heading scrolls the matching heading element into view.
    const headingEl = document.createElement('h2');
    headingEl.textContent = 'Żółty nagłówek ąćęłńóśźż';
    const scrollSpy = vi.fn();
    headingEl.scrollIntoView = scrollSpy;
    document.body.appendChild(headingEl);

    try {
      act(() => {
        native.action({
          action: 'open',
          id: created!.id,
          path: created!.id,
          side: false,
          target: {
            destination: 'page',
            pageId: created!.id,
            heading: 'Żółty nagłówek ąćęłńóśźż',
          },
        });
      });

      await waitFor(() => {
        expect(scrollSpy).toHaveBeenCalled();
      });
    } finally {
      headingEl.remove();
    }
  });

  it('handles IPC navigate to search with query and runs the search with Polish text', async () => {
    const { native } = await mountDesktopShell();

    act(() => {
      native.action({
        action: 'navigate',
        destination: 'search',
        side: false,
        target: {
          destination: 'search',
          query: 'zażółć gęślą',
        },
      });
    });

    await waitFor(() => {
      const state = useAppStore.getState();
      expect(state.activeDestination).toBe('search');
      expect(state.searchQuery).toBe('zażółć gęślą');
    });
  });

  it('catalogs all 55 CommandPalette lifecycle actions plus 5 store UI-only commands without duplicates', () => {
    const ids = ipcUiCommands.commands.map((c) => c.id);
    const uniqueIds = new Set(ids);
    expect(uniqueIds.size).toBe(ids.length);
    expect(ids.length).toBe(60);

    const allAliases = ipcUiCommands.commands.flatMap((c) => c.aliases);
    expect(new Set(allAliases).size).toBe(allAliases.length);
    for (const alias of allAliases) {
      expect(uniqueIds.has(alias)).toBe(false);
    }

    for (const expected of [
      'vault-open-folder',
      'page-reveal-in-folder',
      'page-open-external',
      'page-copy-path',
      'new-from-template',
      'open-weekly',
      'open-monthly',
      'open-backups',
      'open-trash',
      'open-cleanup',
      'open-stats',
      'open-applock',
      'lock-all-notes',
      'toggle-vim',
      'open-themes',
      'open-drawing',
      'toggle-split',
      'open-gym',
      'logs-open',
      'capture-open',
      'tray-calendar-preview',
      'page-open-window',
      'intro-open',
      'component-gallery-open',
      'start-screen-open',
      'system-check-updates',
      'manage-macros',
      'scan-open',
      'journal-yesterday',
      'journal-tomorrow',
      'nav-back',
      'nav-forward',
      'tab-close',
      'tab-next',
      'tab-prev',
      'page-rename',
      'page-trash',
      'page-copy-link',
      'page-history',
      'page-export',
      'page-qr',
      'page-add-property',
      'page-find',
      'page-favorite',
      'page-source',
      'page-reading',
      'page-toggle-mode',
      'toggle-inspector',
      'toggle-chat-pane',
      'shortcuts-sheet',
      'theme-system',
      'language-settings',
      'sync-settings',
      'ai-settings',
      'about',
      'show-shortcuts',
      'resolve-conflicts',
      'global-replace',
      'lock-vault',
      'open-notifications',
    ]) {
      expect(uniqueIds.has(expected), `missing ${expected} in ipcUiCommands.json`).toBe(true);
    }
  });

  it('executes UI-only CommandPalette actions via IPC action=command (including aliases and Polish args)', async () => {
    const { native } = await mountDesktopShell();

    // 1. Toggle inspector (direct ID + palette option alias)
    const initialInspector = useAppStore.getState().inspectorOpen;
    act(() => {
      native.emit('brulion://ipc-action', { action: 'command', id: 'toggle-inspector' });
    });
    expect(useAppStore.getState().inspectorOpen).toBe(!initialInspector);
    act(() => {
      native.emit('brulion://ipc-action', { action: 'command', id: 'restored-toggle-inspector' });
    });
    expect(useAppStore.getState().inspectorOpen).toBe(initialInspector);

    // 2. Toggle AI chat side pane
    const initialChatPane = useAppStore.getState().chatSidePaneOpen;
    act(() => {
      native.emit('brulion://ipc-action', { action: 'command', id: 'toggle-chat-pane' });
    });
    expect(useAppStore.getState().chatSidePaneOpen).toBe(!initialChatPane);

    // 3. Maintenance tabs (`open-backups`, `open-trash`)
    act(() => {
      native.emit('brulion://ipc-action', { action: 'command', id: 'open-backups' });
    });
    await waitFor(() => {
      expect(useAppStore.getState().maintenanceModalOpen).toBe(true);
      expect(useAppStore.getState().maintenanceModalTab).toBe('backups');
    });
    act(() => {
      native.emit('brulion://ipc-action', { action: 'command', id: 'lifecycle-trash' });
    });
    await waitFor(() => {
      expect(useAppStore.getState().maintenanceModalOpen).toBe(true);
      expect(useAppStore.getState().maintenanceModalTab).toBe('trash');
    });

    // 4. Drawing board, logs, shortcuts, conflicts, global-replace, notifications, macros, templates
    act(() => {
      native.emit('brulion://ipc-action', { action: 'command', id: 'open-drawing' });
    });
    expect(useAppStore.getState().drawingBoardOpen).toBe(true);

    act(() => {
      native.emit('brulion://ipc-action', { action: 'command', id: 'logs-open' });
    });
    expect(useAppStore.getState().logsOpen).toBe(true);

    act(() => {
      native.emit('brulion://ipc-action', { action: 'command', id: 'shortcuts-sheet' });
    });
    expect(useAppStore.getState().shortcutsOpen).toBe(true);

    act(() => {
      native.emit('brulion://ipc-action', { action: 'command', id: 'resolve-conflicts' });
    });
    expect(useAppStore.getState().conflictModalOpen).toBe(true);

    act(() => {
      native.emit('brulion://ipc-action', { action: 'command', id: 'global-replace' });
    });
    expect(useAppStore.getState().globalReplaceOpen).toBe(true);

    act(() => {
      native.emit('brulion://ipc-action', { action: 'command', id: 'open-notifications' });
    });
    expect(useAppStore.getState().notificationsOpen).toBe(true);

    act(() => {
      native.emit('brulion://ipc-action', { action: 'command', id: 'new-from-template' });
    });
    expect(useAppStore.getState().templatePickerOpen).toBe(true);

    act(() => {
      native.emit('brulion://ipc-action', { action: 'command', id: 'manage-macros' });
    });
    expect(useAppStore.getState().macroDialog?.mode).toBe('manage');

    // 5. Split pane toggle (open -> close)
    expect(useAppStore.getState().splitPageId).toBeNull();
    act(() => {
      native.emit('brulion://ipc-action', { action: 'command', id: 'toggle-split' });
    });
    await waitFor(() => {
      expect(useAppStore.getState().splitPageId).toBeTruthy();
    });
    act(() => {
      native.emit('brulion://ipc-action', { action: 'command', id: 'toggle-split' });
    });
    expect(useAppStore.getState().splitPageId).toBeNull();

    // 6. Page actions (`page-history`, `page-qr`) dispatch `brulion:page-action`
    const dispatchedActions: string[] = [];
    const onPageAction = (ev: Event) => {
      const detail = (ev as CustomEvent<{ action?: string }>).detail;
      if (detail?.action) dispatchedActions.push(detail.action);
    };
    window.addEventListener('brulion:page-action', onPageAction);
    try {
      act(() => {
        native.emit('brulion://ipc-action', { action: 'command', id: 'page-history' });
        native.emit('brulion://ipc-action', { action: 'command', id: 'page-qr' });
      });
      expect(dispatchedActions).toEqual(['history', 'qr']);
    } finally {
      window.removeEventListener('brulion:page-action', onPageAction);
    }

    // 7. Settings shortcut (`ai-settings`) and periodic note (`open-weekly`)
    act(() => {
      native.emit('brulion://ipc-action', { action: 'command', id: 'ai-settings' });
    });
    await waitFor(() => {
      expect(useAppStore.getState().activeDestination).toBe('settings');
      expect(useAppStore.getState().preferredSettingsSection).toBe('ai');
    });

    const openPeriodicSpy = vi.spyOn(useAppStore.getState(), 'openPeriodicNote');
    act(() => {
      native.emit('brulion://ipc-action', { action: 'command', id: 'open-weekly' });
    });
    expect(openPeriodicSpy).toHaveBeenCalledWith('weekly');

    // 8. `new-folder` with Polish argument creates the folder via `params.arg`
    act(() => {
      native.emit('brulion://ipc-action', {
        action: 'command',
        id: 'new-folder',
        params: { arg: 'Projekty żółwia' },
      });
    });
    await waitFor(() => {
      const folders = useAppStore.getState().tree?.folders ?? [];
      expect(folders.some((f) => f.name === 'Projekty żółwia')).toBe(true);
    });

    // 9. `sync-now` triggers store sync
    const triggerSyncSpy = vi.spyOn(useAppStore.getState(), 'triggerSync');
    act(() => {
      native.emit('brulion://ipc-action', { action: 'command', id: 'sync-now' });
    });
    expect(triggerSyncSpy).toHaveBeenCalledTimes(1);
  });
});
