import { act, screen, waitFor } from '@testing-library/react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport } from '@/rpc';
import { resetStartupTimingForTests } from '@/shell/startupTiming';
import { useAppStore } from '@/store/appStore';
import { startApp } from './boot';

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (err: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const mounted: Array<{ el: HTMLElement; root: Root | null }> = [];

function mountPoint() {
  const el = document.createElement('div');
  el.id = 'root';
  document.body.append(el);
  const entry: { el: HTMLElement; root: Root | null } = { el, root: null };
  mounted.push(entry);
  const createRootFn = (container: HTMLElement) => {
    entry.root = createRoot(container);
    return entry.root;
  };
  return { el, createRootFn };
}

beforeEach(() => {
  resetStartupTimingForTests();
});

afterEach(() => {
  for (const { el, root } of mounted.splice(0)) {
    act(() => {
      try {
        root?.unmount();
      } catch {
        // Already unmounted by the error path.
      }
    });
    el.remove();
  }
});

describe('startApp', () => {
  it('paints the boot frame at once, before the runtime is up, then mounts the app', async () => {
    const runtime = deferred<{ client: BrulionClient }>();
    const { el, createRootFn } = mountPoint();
    let started!: Promise<void>;
    act(() => {
      started = startApp(el, { initRuntime: () => runtime.promise, createRootFn });
    });

    expect(screen.getByTestId('boot-frame')).toBeInTheDocument();
    expect(screen.getByRole('status', { name: 'Brulion' })).toBeInTheDocument();
    expect(useAppStore.getState().client).toBeNull();

    const client = new BrulionClient(createMockTransport());
    await act(async () => {
      runtime.resolve({ client });
      await started;
    });
    await waitFor(() => expect(useAppStore.getState().ready).toBe(true));
    await screen.findByTestId('journal-view');
    expect(screen.queryByTestId('boot-frame')).toBeNull();

    // The WebView's startup timeline: script start → runtime → interactive, logged once.
    const mark = (name: string) => performance.getEntriesByName(`brulion:${name}`, 'mark');
    await waitFor(() => expect(mark('interactive')).toHaveLength(1));
    expect(mark('boot')).toHaveLength(1);
    expect(mark('runtime')).toHaveLength(1);
    expect(mark('boot')[0]!.startTime).toBeLessThanOrEqual(mark('runtime')[0]!.startTime);
    expect(mark('runtime')[0]!.startTime).toBeLessThanOrEqual(mark('interactive')[0]!.startTime);
    const { reportInteractive } = await import('@/shell/startupTiming');
    expect(reportInteractive()).toBeNull();
  });

  it('shows the reason and a reload button when the runtime cannot start', async () => {
    const { el, createRootFn } = mountPoint();
    await act(async () => {
      await startApp(el, {
        initRuntime: () => Promise.reject(new Error('Brulion Tauri runtime is unavailable')),
        createRootFn,
      });
    });
    expect(screen.queryByTestId('boot-frame')).toBeNull();
    expect(screen.getByTestId('boot-error')).toHaveTextContent(
      'Brulion Tauri runtime is unavailable',
    );
    expect(screen.getByRole('button')).toBeInTheDocument();
  });
});

describe('App before its dictionary is loaded', () => {
  it('keeps the boot frame until the notebook language is loaded, then shows the app in it', async () => {
    vi.resetModules();
    let releaseGerman!: () => void;
    const germanGate = new Promise<void>((resolve) => {
      releaseGerman = resolve;
    });
    vi.doMock('@/i18n/de', async (importOriginal: () => Promise<Record<string, unknown>>) => {
      await germanGate;
      return importOriginal();
    });
    try {
      const fresh = await import('./boot');
      const rpc = await import('@/rpc');
      const store = await import('@/store/appStore');
      const i18n = await import('@/i18n');
      await i18n.loadLanguage('pl');
      expect(i18n.isLanguageLoaded('de')).toBe(false);

      const { el, createRootFn } = mountPoint();
      const client = new rpc.BrulionClient(rpc.createMockTransport({ language: 'de' }));
      await act(async () => {
        await fresh.startApp(el, { initRuntime: async () => ({ client }), createRootFn });
      });
      await waitFor(() => expect(store.useAppStore.getState().ready).toBe(true));
      // Ready, but German is not there yet: no Polish app flashes up meanwhile.
      expect(screen.getByTestId('boot-frame')).toBeInTheDocument();
      expect(screen.queryByTestId('journal-view')).toBeNull();

      await act(async () => {
        releaseGerman();
        await i18n.loadLanguage('de');
      });
      await screen.findByTestId('journal-view');
      expect(screen.queryByTestId('boot-frame')).toBeNull();
      expect(window.localStorage.getItem('brulion.uiLanguage')).toBe('de');
      store.useAppStore.getState().dispose();
    } finally {
      vi.doUnmock('@/i18n/de');
      window.localStorage.clear();
    }
  });

  it("keeps the font size Android reported while the dictionary was loading, times the user's zoom", async () => {
    vi.resetModules();
    let releaseGerman!: () => void;
    const germanGate = new Promise<void>((resolve) => {
      releaseGerman = resolve;
    });
    vi.doMock('@/i18n/de', async (importOriginal: () => Promise<Record<string, unknown>>) => {
      await germanGate;
      return importOriginal();
    });
    const { style } = document.documentElement;
    try {
      const fresh = await import('./boot');
      const rpc = await import('@/rpc');
      const store = await import('@/store/appStore');
      const i18n = await import('@/i18n');
      await i18n.loadLanguage('pl');
      window.localStorage.setItem('brulion.fontScale', '1.1');

      const { el, createRootFn } = mountPoint();
      const client = new rpc.BrulionClient(rpc.createMockTransport({ language: 'de' }));
      await act(async () => {
        await fresh.startApp(el, { initRuntime: async () => ({ client }), createRootFn });
      });
      await waitFor(() => expect(store.useAppStore.getState().ready).toBe(true));
      expect(screen.getByTestId('boot-frame')).toBeInTheDocument();
      // The plugin's last report of the start (AndroidInsetsObserver.kt): it sends no equal one.
      style.setProperty('--brulion-font-scale', '1.15');

      await act(async () => {
        releaseGerman();
        await i18n.loadLanguage('de');
      });
      await screen.findByTestId('journal-view');
      expect(style.getPropertyValue('--brulion-font-scale')).toBe('1.15');
      expect(style.getPropertyValue('--brulion-ui-zoom')).toBe('1.1');
      store.useAppStore.getState().dispose();
    } finally {
      vi.doUnmock('@/i18n/de');
      window.localStorage.clear();
    }
  });

  it('keeps the app mounted when switching to an unloaded language after startup', async () => {
    vi.resetModules();
    let releaseEnglish!: () => void;
    const englishGate = new Promise<void>((resolve) => {
      releaseEnglish = resolve;
    });
    vi.doMock('@/i18n/en', async (importOriginal: () => Promise<Record<string, unknown>>) => {
      await englishGate;
      return importOriginal();
    });
    try {
      const fresh = await import('./boot');
      const rpc = await import('@/rpc');
      const store = await import('@/store/appStore');
      const i18n = await import('@/i18n');
      await i18n.loadLanguage('pl');
      expect(i18n.isLanguageLoaded('en')).toBe(false);

      const { el, createRootFn } = mountPoint();
      const client = new rpc.BrulionClient(rpc.createMockTransport({ language: 'pl' }));
      await act(async () => {
        await fresh.startApp(el, { initRuntime: async () => ({ client }), createRootFn });
      });
      await waitFor(() => expect(store.useAppStore.getState().ready).toBe(true));
      const journalBefore = await screen.findByTestId('journal-view');
      expect(screen.queryByTestId('boot-frame')).toBeNull();

      // Switch UI language to English while its chunk is still loading: the shell must stay
      // mounted (preserving view/local state such as the active Settings section) rather than
      // flashing back to BootFrame.
      act(() => {
        store.useAppStore.setState({ language: 'en' });
      });
      expect(screen.queryByTestId('boot-frame')).toBeNull();
      expect(screen.getByTestId('journal-view')).toBe(journalBefore);

      await act(async () => {
        releaseEnglish();
        await i18n.loadLanguage('en');
      });
      expect(screen.getByTestId('journal-view')).toBe(journalBefore);
      expect(i18n.isLanguageLoaded('en')).toBe(true);
      expect(window.localStorage.getItem('brulion.uiLanguage')).toBe('en');
      store.useAppStore.getState().dispose();
    } finally {
      vi.doUnmock('@/i18n/en');
      window.localStorage.clear();
    }
  });
});
