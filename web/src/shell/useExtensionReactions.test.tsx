import { act, cleanup, render, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ExtensionSummary } from '@/rpc/protocol';
import { useAppStore } from '@/store/appStore';
import { luauExtensionsKey } from './destinations';
import { useExtensionReactions } from './useExtensionReactions';

function Shell({ ready = true }: { ready?: boolean }) {
  useExtensionReactions(ready);
  return null;
}

/** Stands in for the app: answers what the window tells with `wanted`, and may ask later. */
function nativeApp(wanted: number) {
  const app = { wanted, told: [] as unknown[], ask: (_asked: number) => {} };
  let hears = (_event: { payload: number }) => {};
  window.__TAURI_INTERNALS__ = {
    invoke: vi.fn(async (command: string, args: Record<string, unknown> = {}) => {
      if (command === 'ext_vm_report_window') {
        app.told.push(args);
        return app.wanted;
      }
      return command === 'plugin:event|listen' ? 1 : undefined;
    }),
    transformCallback: vi.fn((handler: typeof hears) => {
      hears = handler;
      return 7;
    }),
  };
  app.ask = (asked) => {
    app.wanted = asked;
    act(() => hears({ payload: asked }));
  };
  return app;
}

const lock = (locked: boolean) =>
  useAppStore.setState((s) => ({ lockStatus: { ...s.lockStatus, locked } }));

const plugin = (over: Partial<ExtensionSummary>): ExtensionSummary => ({
  id: 'wasm:Wtyczki/Żółw.md',
  name: 'Żółw',
  description: '',
  enabled: true,
  builtIn: false,
  trusted: true,
  commands: [],
  ...over,
});

describe('what the reactions of extensions need of the main window', () => {
  beforeEach(() => {
    useAppStore.getState().dispose();
    useAppStore.setState({
      restrictedMode: false,
      activeDestination: 'journal',
      activePageId: null,
      activeFilePath: null,
    });
    lock(false);
  });

  afterEach(() => {
    cleanup();
    delete window.__TAURI_INTERNALS__;
    lock(false);
    useAppStore.getState().dispose();
  });

  it('tells whether they may run, and of no view that nobody asked for', async () => {
    const app = nativeApp(0);
    const { rerender } = render(<Shell ready={false} />);
    expect(app.told).toEqual([]);
    rerender(<Shell />);
    await waitFor(() => expect(app.told).toEqual([{ restricted: false, route: null }]));

    act(() => useAppStore.setState({ activeDestination: 'tasks' }));
    act(() => useAppStore.setState({ restrictedMode: true }));
    await waitFor(() => expect(app.told).toHaveLength(2));
    expect(app.told[1]).toEqual({ restricted: true, route: null });
  });

  it('tells the view on screen while one asks, by the names extensions know', async () => {
    const app = nativeApp(0);
    render(<Shell />);
    await waitFor(() => expect(app.told).toHaveLength(1));
    app.told.length = 0;

    app.ask(1);
    // `src-tauri/src/reactions.rs::WindowRoute` requires all 5 `String` fields with no `#[serde(default)]`.
    await waitFor(() =>
      expect(app.told).toEqual([
        { restricted: false, route: { view: 'journals', path: '', date: '', extension: '', name: '' } },
      ]),
    );
    app.told.length = 0;
    act(() =>
      useAppStore.setState({ activeDestination: 'page', activePageId: 'Żółwie/Łąka.md' }),
    );
    act(() => useAppStore.setState({ toasts: [] }));
    act(() =>
      useAppStore.setState({
        activeDestination: 'calendar',
        activePageId: null,
        selectedCalendarDate: '2026-12-24',
      }),
    );
    act(() =>
      useAppStore.setState({
        activeDestination: 'extension',
        activeExtensionId: 'page:Tablica.md',
        activeExtensionViewId: 'main',
      }),
    );
    await waitFor(() => expect(app.told).toHaveLength(3));
    expect(app.told.map((args) => (args as { route: unknown }).route)).toEqual([
      { view: 'page', path: 'Żółwie/Łąka.md', date: '', extension: '', name: '' },
      { view: 'calendar', path: '', date: '2026-12-24', extension: '', name: '' },
      { view: 'extension', path: '', date: '', extension: 'page:Tablica.md', name: 'main' },
    ]);

    // Asked anew (another notebook, the extension loaded again), it says the same view again.
    app.told.length = 0;
    app.ask(2);
    await waitFor(() => expect(app.told).toHaveLength(1));
    app.ask(0);
    act(() => useAppStore.setState({ activeDestination: 'tasks' }));
    expect(app.told).toHaveLength(1);
  });

  it('says nothing of the view of a locked app', async () => {
    const app = nativeApp(3);
    lock(true);
    render(<Shell />);
    await waitFor(() => expect(app.told).toEqual([{ restricted: false, route: null }]));
    act(() => useAppStore.setState({ activeDestination: 'calendar' }));
    expect(app.told).toHaveLength(1);
    act(() => lock(false));
    await waitFor(() => expect(app.told).toHaveLength(2));
  });

  it('starts the VM for a plugin that reacts, and only while it may run', () => {
    expect(luauExtensionsKey([plugin({})])).toBe('');
    const reacts = plugin({ reactions: ['task'] });
    expect(luauExtensionsKey([reacts])).toBe('wasm:Wtyczki/Żółw.md');
    expect(luauExtensionsKey([{ ...reacts, trusted: false }])).toBe('');
    expect(luauExtensionsKey([{ ...reacts, enabled: false }])).toBe('');
  });
});
