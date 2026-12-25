import { act, cleanup, fireEvent, render, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ShellEvent } from '@/rpc';
import { encryptedToday, OTHER_NOTEBOOK } from '@/test/encryptedToday';

// The main window with the dialog of the quick capture, and the capture's own window, which is
// hidden and never closed: two apps with modules (and so a memory) of their own over one shell and
// one storage, today's page encrypted.

const DRAFT_KEY = 'brulion.quickCapture.draft.v2:';
type Modules = Awaited<ReturnType<typeof newModules>>;

async function newModules() {
  vi.resetModules();
  const { App } = await import('@/App');
  const { loadLanguage } = await import('@/i18n');
  const { useAppStore } = await import('@/store/appStore');
  const { unsavedDrafts } = await import('./sessionDrafts');
  await loadLanguage('en');
  return { App, useAppStore, unsavedDrafts };
}

let windows: Modules[] = [];

/** The other windows of a browser are told of a change of the storage. */
function tellOfTheStorage() {
  const { setItem, removeItem } = Storage.prototype;
  const tell = (key: string) => window.dispatchEvent(new StorageEvent('storage', { key }));
  vi.spyOn(Storage.prototype, 'setItem').mockImplementation(function (this: Storage, key, value) {
    setItem.call(this, key, value);
    tell(key);
  });
  vi.spyOn(Storage.prototype, 'removeItem').mockImplementation(function (this: Storage, key) {
    removeItem.call(this, key);
    tell(key);
  });
}

async function openBoth({ isPlain = false, isOpen = false } = {}) {
  const server = encryptedToday();
  server.isPlain = isPlain;
  server.open = isOpen;
  const main = await newModules();
  const own = await newModules();
  windows = [main, own];
  render(<main.App client={server.client} />);
  const { container } = render(<own.App client={server.client} windowKindOverride="quick-capture" />);
  const isRead = ({ useAppStore }: Modules) =>
    useAppStore.getState().journalDays.some((day) => day.isToday);
  await waitFor(() => expect(windows.every(isRead)).toBe(true));
  const ownField = () => within(container).getByTestId<HTMLTextAreaElement>('capture-textarea');
  await waitFor(() => expect(ownField()).toBeInTheDocument());
  // Used once, and hidden with its own button.
  fireEvent.keyDown(ownField(), { key: 'Escape' });

  const state = () => main.useAppStore.getState();
  const dialog = () => document.querySelector<HTMLElement>('[data-host="modal"]');
  const field = () => within(dialog()!).getByTestId<HTMLTextAreaElement>('capture-textarea');
  const home = state().vaultPath;
  return {
    server,
    main,
    own,
    home,
    field,
    ownField,
    state,
    stored: () => window.localStorage.getItem(DRAFT_KEY + home),
    open: async (text = '') => {
      act(() => state().openQuickCapture(text));
      await waitFor(() => expect(dialog()).not.toBeNull());
      await act(async () => {});
    },
    close: async () => {
      act(() => state().closeQuickCapture());
      await waitFor(() => expect(dialog()).toBeNull());
    },
    choose: (target: string) =>
      fireEvent.click(within(dialog()!).getByTestId(`capture-target-${target}`)),
    type: (value: string) => fireEvent.change(field(), { target: { value } }),
    lock: async (event: Partial<Extract<ShellEvent, { type: 'encryption.locked' }>>) => {
      server.open = false;
      await server.emit({ type: 'encryption.locked', ...event });
      await act(async () => {});
    },
    readDays: () =>
      act(async () => {
        for (const { useAppStore } of windows) await useAppStore.getState().refreshCoreData();
      }),
  };
}

beforeEach(() => {
  window.localStorage.clear();
  tellOfTheStorage();
});

afterEach(() => {
  cleanup();
  for (const { useAppStore } of windows) useAppStore.getState().dispose();
  windows = [];
  vi.restoreAllMocks();
  window.localStorage.clear();
});

describe('the hidden window of the quick capture leaves the draft of the dialog alone', () => {
  it('when the time of the encrypted notes is over', async () => {
    const app = await openBoth({ isOpen: true });
    await app.open();
    app.choose('page');
    app.type('Lista lektur');
    await app.lock({ timeOver: true });
    expect(app.field().value).toBe('Lista lektur');
    expect(app.stored()).toBe('Lista lektur');
    expect(app.own.unsavedDrafts()).toEqual([]);
  }, 30_000);

  it('when notes are locked by hand', async () => {
    const app = await openBoth({ isOpen: true });
    await app.open();
    app.choose('page');
    app.type('Lista lektur');
    await app.close();
    await app.lock({ pageId: 'Sejf.mdenc', byHand: true });
    await app.lock({ byHand: true });
    await app.open();
    expect(app.field().value).toBe('Lista lektur');
    expect(app.own.unsavedDrafts()).toEqual([]);
  }, 30_000);

  it('when another notebook is opened and left again', async () => {
    const app = await openBoth();
    await app.open();
    app.choose('page');
    app.type('Lista lektur');
    await app.close();
    for (const path of [OTHER_NOTEBOOK, app.home]) {
      await act(async () => void (await app.state().openVault(path)));
      await app.readDays();
    }
    await app.open();
    expect(app.field().value).toBe('Lista lektur');
    expect(app.own.unsavedDrafts()).toEqual([]);
  }, 30_000);

  it('when today’s page is encrypted after it was typed', async () => {
    const app = await openBoth({ isPlain: true });
    await app.open();
    app.type('Kupić żółty ser');
    await app.close();
    expect(app.stored()).toBe('Kupić żółty ser');
    app.server.isPlain = false;
    app.server.open = true;
    await app.readDays();
    expect(app.own.unsavedDrafts()).toEqual([]);
    await app.lock({ byHand: true });
    await app.open();
    expect(app.field().value).toBe('Kupić żółty ser');
  }, 30_000);
});

it('the capture’s window that was hidden before its notebook was there leaves it alone, too', async () => {
  const app = await openBoth({ isPlain: true });
  const { useAppStore } = app.own;
  act(() => useAppStore.setState({ ready: false }));
  cleanup();
  render(<app.main.App client={app.server.client} />);
  const bootstrap = useAppStore.getState().bootstrap;
  let start = () => {};
  useAppStore.setState({
    bootstrap: (client) =>
      new Promise<void>((resolve) => (start = () => void bootstrap(client).then(resolve))),
  });
  render(<app.own.App client={app.server.client} windowKindOverride="quick-capture" />);
  fireEvent.blur(window);
  await waitFor(() => expect(app.state().ready).toBe(true));
  await app.open();
  app.type('Kupić żółty ser');
  await app.close();
  app.server.isPlain = false;
  await act(async () => start());
  await waitFor(() => expect(useAppStore.getState().ready).toBe(true));
  await app.readDays();
  expect(app.stored()).toBe('Kupić żółty ser');
  expect(app.own.unsavedDrafts()).toEqual([]);
  useAppStore.setState({ bootstrap });
}, 30_000);

it('the capture’s window takes a stored text off the disk once the user is back in it', async () => {
  const app = await openBoth({ isPlain: true });
  await app.open();
  app.type('Kupić żółty ser');
  await app.close();
  app.server.isPlain = false;
  await app.readDays();
  expect(app.stored()).toBe('Kupić żółty ser');
  fireEvent.focus(window);
  await waitFor(() => expect(app.stored()).toBeNull());
  expect(app.ownField().value).toBe('Kupić żółty ser');
  // It is in the memory of that window alone, and a quit names it.
  expect(app.own.unsavedDrafts()).toHaveLength(1);
}, 30_000);
