import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { loadLanguage } from '@/i18n';
import { RpcCallError } from '@/rpc';
import { TrayCalendarBody } from '@/shell/TrayCalendarPopup';
import { useAppStore } from '@/store/appStore';
import { DAY_IS_LOCKED, encryptedToday, OTHER_NOTEBOOK } from '@/test/encryptedToday';
import {
  forgetPageDrafts,
  renamePageDrafts,
  showSecretSessionDrafts,
  unsavedDrafts,
  watchSessionDrafts,
} from './sessionDrafts';

// A day whose journal page is encrypted (`journals/2026-12-24.mdenc`): the journal leads to that
// page, and what is typed for the day stays where it was typed when the page is locked.

interface SpeechMock {
  start: () => void;
  stop: () => void;
  onresult?: (ev: {
    results: ArrayLike<{ isFinal: boolean; 0: { transcript: string } }>;
  }) => void;
}

const initialState = useAppStore.getState();
const OLD_DRAFT_KEY = 'brulion.quickCapture.draft.v1';
const DRAFT_KEY = 'brulion.quickCapture.draft.v2:';
const OTHER = OTHER_NOTEBOOK;

async function openApp() {
  const server = encryptedToday();
  render(<App client={server.client} />);
  await screen.findByTestId('app-shell');
  await waitFor(() =>
    expect(useAppStore.getState().journalDays.some((day) => day.encrypted)).toBe(true),
  );
  return server;
}

async function openCapture(text = '') {
  act(() => useAppStore.getState().openQuickCapture(text));
  await screen.findByTestId('quick-capture');
}

async function closeCapture() {
  act(() => useAppStore.getState().closeQuickCapture());
  await waitFor(() => expect(screen.queryByTestId('quick-capture')).toBeNull());
}

const type = (value: string) => fireEvent.change(field(), { target: { value } });
const state = () => useAppStore.getState();
const refresh = () => act(async () => void (await state().refreshCoreData()));
const openNotebook = (path: string) =>
  act(async () => void (await useAppStore.getState().openVault(path)));
const stored = (vaultPath = state().vaultPath) =>
  window.localStorage.getItem(DRAFT_KEY + vaultPath);
const field = () => screen.getByTestId<HTMLTextAreaElement>('capture-textarea');

beforeEach(async () => {
  await loadLanguage('en');
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
  window.localStorage.clear();
});

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  useAppStore.setState(initialState, true);
  window.localStorage.clear();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('today’s page is encrypted', () => {
  it('the journal shows no field for the day, and opens its page', async () => {
    const { calls } = await openApp();
    await act(() => useAppStore.getState().navigate({ destination: 'journal' }));
    const today = await screen.findByTestId('journal-day-today');
    expect(within(today).getByText('This note is encrypted')).toBeInTheDocument();
    expect(within(today).queryByTestId('outliner-append-input')).toBeNull();
    expect(within(today).queryByRole('textbox')).toBeNull();
    expect(within(today).queryByTestId('journal-today-insert-image-btn')).toBeNull();

    const { pageId } = useAppStore.getState().journalDays.find((day) => day.isToday)!;
    fireEvent.click(within(today).getByRole('button', { name: 'Open as page' }));
    await waitFor(() =>
      expect(calls).toContainEqual({ method: 'page.read', params: { pageId } }),
    );
  }, 20_000);

  it('a quick capture says that it is locked and keeps the text, off the disk', async () => {
    await openApp();
    for (const target of ['journal', 'task']) {
      await openCapture('Prezent dla Łucji');
      fireEvent.click(screen.getByTestId(`capture-target-${target}`));
      fireEvent.click(screen.getByTestId('capture-save-btn'));
      expect(await screen.findByTestId('capture-error')).toHaveTextContent(DAY_IS_LOCKED);
      expect(field().value).toBe('Prezent dla Łucji');
      // The storage is a file on the disk, and the day is one the user encrypted.
      expect(stored()).toBeNull();

      // Closed and opened again (to unlock the page), the text is still there.
      await closeCapture();
      await openCapture();
      expect(field().value).toBe('Prezent dla Łucji');
      // Chosen for a page now, it is still what was typed for that day.
      fireEvent.click(screen.getByTestId('capture-target-page'));
      expect(stored()).toBeNull();
      fireEvent.change(field(), { target: { value: '' } });
      await closeCapture();
    }

    // What was a page's from the start is stored, and outlives the app, as any other draft.
    await openCapture();
    fireEvent.click(screen.getByTestId('capture-target-page'));
    fireEvent.change(field(), { target: { value: 'Lista lektur' } });
    await waitFor(() => expect(stored()).toBe('Lista lektur'));
  }, 30_000);

  it('a recording for it is copied nowhere while it is locked', async () => {
    const { calls } = await openApp();
    class Recorder {
      state = 'inactive';
      mimeType = 'audio/webm';
      ondataavailable?: (ev: { data: Blob }) => void;
      onstop?: () => void;
      start() {
        this.state = 'recording';
      }
      stop() {
        this.state = 'inactive';
        this.ondataavailable?.({ data: new Blob(['żółć']) });
        this.onstop?.();
      }
    }
    vi.stubGlobal('MediaRecorder', Recorder);
    const getUserMedia = async () => ({ getTracks: () => [{ stop: () => {} }] });
    vi.stubGlobal('navigator', Object.assign(navigator, { mediaDevices: { getUserMedia } }));
    await openCapture('Prezent dla Łucji');
    fireEvent.click(screen.getByTestId('voice-record-btn'));
    fireEvent.click(await screen.findByTestId('voice-stop-btn'));
    await screen.findByTestId('voice-filename');
    fireEvent.click(screen.getByTestId('capture-save-btn'));
    expect(await screen.findByTestId('capture-error')).toHaveTextContent(/encrypted and locked/);
    expect(calls.map(({ method }) => method)).not.toContain('page.saveAttachment');
  }, 20_000);

  it('a draft for it is never shown or stored in another notebook', async () => {
    await openApp();
    const home = useAppStore.getState().vaultPath;
    await openCapture('Prezent dla Łucji');
    await closeCapture();

    await openNotebook(OTHER);
    await openCapture();
    expect(field().value).toBe('');
    expect(stored()).toBeNull();
    await closeCapture();

    await openNotebook(home);
    await openCapture();
    expect(field().value).toBe('Prezent dla Łucji');
    // Also with the capture open while another notebook takes the place of this one.
    await openNotebook(OTHER);
    await waitFor(() => expect(field().value).toBe(''));
    expect(stored()).toBeNull();
    fireEvent.change(field(), { target: { value: 'Jawna myśl' } });
    await waitFor(() => expect(stored()).toBe('Jawna myśl'));
  }, 30_000);

  it('a draft typed while the page is open goes with its lock and comes back with it', async () => {
    const server = await openApp();
    server.open = true;
    await openCapture('Prezent dla Łucji');
    await act(async () => {});

    // The time was over: hidden, also from the open field.
    server.open = false;
    await server.emit({ type: 'encryption.locked', timeOver: true });
    await waitFor(() => expect(field().value).toBe(''));
    expect(stored()).toBeNull();
    fireEvent.change(field(), { target: { value: 'i dla Zosi' } });
    await closeCapture();
    server.open = true;
    await openCapture();
    await waitFor(() => expect(field().value).toBe('Prezent dla Łucji\ni dla Zosi'));

    // Another notebook hides it, too; a lock by hand drops it.
    const home = useAppStore.getState().vaultPath;
    await closeCapture();
    await openNotebook(OTHER);
    await openNotebook(home);
    await openCapture();
    await waitFor(() => expect(field().value).toBe('Prezent dla Łucji\ni dla Zosi'));
    server.open = false;
    await act(async () => useAppStore.getState().lockEncryptedNote());
    await waitFor(() => expect(field().value).toBe(''));
    server.open = true;
    await closeCapture();
    await openCapture();
    await act(async () => {});
    expect(field().value).toBe('');
  }, 30_000);

  it('a draft for it stays off the disk after the target, the day and the dialog change', async () => {
    const server = await openApp();
    await openCapture('Prezent dla Łucji');
    fireEvent.click(screen.getByTestId('capture-target-page'));
    await closeCapture();
    await openCapture();
    expect(field().value).toBe('Prezent dla Łucji');
    expect(stored()).toBeNull();

    // After midnight: the new day is a plain one.
    fireEvent.click(screen.getByTestId('capture-target-journal'));
    server.isPlain = true;
    await refresh();
    await closeCapture();
    await openCapture();
    type('Prezent dla Łucji i Zosi');
    expect(field().value).toBe('Prezent dla Łucji i Zosi');
    expect(stored()).toBeNull();
  }, 30_000);

  it('every notebook keeps the draft typed in it, however the capture goes between them', async () => {
    await openApp();
    const home = state().vaultPath;
    await openCapture();
    type('Prezent dla Łucji');
    await openNotebook(OTHER);
    type('Jawna myśl');
    await openNotebook(home);
    expect(field().value).toBe('Prezent dla Łucji');
    expect(stored(OTHER)).toBe('Jawna myśl');
    await openNotebook(OTHER);
    expect(field().value).toBe('Jawna myśl');
  }, 30_000);

  it('a stored draft of another notebook is neither shown nor ended there', async () => {
    const server = await openApp();
    const home = state().vaultPath;
    await openNotebook(OTHER);
    await openCapture();
    type('Jawna myśl');
    await openNotebook(home);
    expect(field().value).toBe('');
    type('Prezent dla Łucji');
    server.open = true;
    fireEvent.click(screen.getByTestId('capture-save-btn'));
    await waitFor(() => expect(screen.queryByTestId('quick-capture')).toBeNull());
    await openCapture();
    expect(field().value).toBe('');
    expect(stored(OTHER)).toBe('Jawna myśl');

    // Nor when the one that is typed there is hidden by a lock.
    await act(async () => {});
    type('Prezent dla Zosi');
    server.open = false;
    await server.emit({ type: 'encryption.locked', timeOver: true });
    expect(field().value).toBe('');
    await openNotebook(OTHER);
    expect(field().value).toBe('Jawna myśl');
  }, 30_000);

  it('the draft of an older version is for the notebook whose capture is opened first', async () => {
    window.localStorage.setItem(OLD_DRAFT_KEY, 'Dawna myśl');
    await openApp();
    const home = state().vaultPath;
    await openNotebook(OTHER);
    expect(window.localStorage.getItem(OLD_DRAFT_KEY)).toBe('Dawna myśl');
    await openCapture();
    expect(field().value).toBe('Dawna myśl');
    expect(screen.getByTestId('capture-draft-restored')).toBeInTheDocument();
    expect(window.localStorage.getItem(OLD_DRAFT_KEY)).toBeNull();
    expect(stored()).toBe('Dawna myśl');
    await openNotebook(home);
    expect(field().value).toBe('');

    // A storage that takes nothing keeps it where it is.
    window.localStorage.setItem(OLD_DRAFT_KEY, 'Druga dawna myśl');
    await openNotebook(OTHER);
    await closeCapture();
    window.localStorage.setItem(OLD_DRAFT_KEY, 'Trzecia dawna myśl');
    const full = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new DOMException('pełny', 'QuotaExceededError');
    });
    await openCapture();
    full.mockRestore();
    expect(window.localStorage.getItem(OLD_DRAFT_KEY)).toBe('Trzecia dawna myśl');
  }, 30_000);

  it('what is typed while its page is locked alone is no secret of it', async () => {
    const server = await openApp();
    server.open = true;
    await openCapture();
    await act(async () => {});
    server.open = false;
    await server.emit({ type: 'encryption.locked', pageId: server.todayId, byHand: true });
    type('Prezent dla Łucji');
    // (Another page's lock comes after it.)
    await server.emit({ type: 'encryption.locked', byHand: true });
    expect(field().value).toBe('Prezent dla Łucji');
  }, 30_000);

  it('every listener of the drafts hears of this one, also after another stopped', async () => {
    await openApp();
    const heard = vi.fn();
    const stopFirst = watchSessionDrafts(() => {});
    const stop = watchSessionDrafts(heard);
    stopFirst();
    await openCapture('Prezent dla Łucji');
    await act(async () => {});
    expect(heard).toHaveBeenCalled();
    stop();
  }, 30_000);

  it('a text that is handed over goes after the draft that is there', async () => {
    await openApp();
    await openCapture('Prezent dla Łucji');
    await closeCapture();
    await openCapture('https://przykład.pl');
    expect(field().value).toBe('Prezent dla Łucji\nhttps://przykład.pl');
    await closeCapture();
    await openCapture('https://przykład.pl');
    const bar = screen.getByTestId('capture-draft-restored');
    fireEvent.click(within(bar).getByRole('button'));
    expect(field().value).toBe('');
  }, 30_000);

  it('what is typed before the day is known is for its own notebook', async () => {
    await openApp();
    const home = state().vaultPath;
    await openCapture();
    act(() => useAppStore.setState({ journalDays: [] }));
    type('Prezent dla Łucji');
    await openNotebook(OTHER);
    expect(field().value).toBe('');
    expect(stored()).toBeNull();
    await openNotebook(home);
    expect(field().value).toBe('Prezent dla Łucji');
    expect(stored()).toBeNull();

    // So it is when it is meant for a page of its own by the time the day is known.
    type('');
    act(() => useAppStore.setState({ journalDays: [] }));
    type('Prezent dla Zosi');
    fireEvent.click(screen.getByTestId('capture-target-page'));
    await refresh();
    expect(field().value).toBe('Prezent dla Zosi');
    expect(stored()).toBeNull();

    // A day that turns out to be plain has it stored, as ever.
    await openNotebook(OTHER);
    act(() => useAppStore.setState({ journalDays: [] }));
    type('Jawna myśl');
    expect(stored()).toBeNull();
    await refresh();
    expect(stored()).toBe('Jawna myśl');
  }, 30_000);

  it('a hidden draft is back once its page is decrypted for good', async () => {
    const server = await openApp();
    server.open = true;
    await openCapture('Prezent dla Łucji');
    await act(async () => {});
    server.open = false;
    await server.emit({ type: 'encryption.locked', timeOver: true });
    expect(field().value).toBe('');

    await act(async () => void (await state().decryptNotePermanently(server.todayId, 'hasło')));
    expect(field().value).toBe('Prezent dla Łucji');
    expect(stored()).toBeNull();
    // No lock has it any more: there is no key that would bring it back.
    await server.emit({ type: 'encryption.locked', timeOver: true });
    expect(field().value).toBe('Prezent dla Łucji');
  }, 30_000);

  it('a draft in memory alone is work that a quit asks about, and goes with its page', async () => {
    const server = await openApp();
    const vaultPath = state().vaultPath;
    const found = () =>
      unsavedDrafts().map(({ kind, vaultPath: of, pageId, hidden }) => [kind, of, pageId, hidden]);
    let told = 0;
    const stop = watchSessionDrafts(() => (told += 1));
    server.open = true;
    await openCapture('Prezent dla Łucji');
    await act(async () => {});
    expect(found()).toEqual([['capture', vaultPath, server.todayId, false]]);
    expect(told).toBeGreaterThan(0);

    // Hidden, it is named to nobody, and it follows its page to another name.
    server.open = false;
    await server.emit({ type: 'encryption.locked', timeOver: true });
    expect(found()).toEqual([['capture', vaultPath, null, true]]);
    act(() => renamePageDrafts(vaultPath, server.todayId, 'Wigilia.mdenc'));
    act(() => showSecretSessionDrafts({ vaultPath, pageId: 'Wigilia.mdenc' }));
    expect(field().value).toBe('Prezent dla Łucji');

    // The page is deleted: a text on the screen stays, a hidden one has nothing to come back with.
    act(() => forgetPageDrafts(vaultPath, 'Wigilia.mdenc'));
    expect(field().value).toBe('Prezent dla Łucji');
    server.open = true;
    fireEvent.focus(window);
    await act(async () => {});
    type('');
    type('Prezent dla Zosi');
    server.open = false;
    await server.emit({ type: 'encryption.locked', timeOver: true });
    act(() => forgetPageDrafts(vaultPath, server.todayId));
    expect(found()).toEqual([]);

    // What is stored is in a file.
    fireEvent.click(screen.getByTestId('capture-target-page'));
    type('Lista lektur');
    expect(stored()).toBe('Lista lektur');
    expect(found()).toEqual([]);
    stop();
  }, 30_000);

  it.each(['journal', 'page'])(
    'a stored draft (typed for the %s) that was only looked at outlives a lock by hand',
    async (typedFor) => {
      const server = await openApp();
      server.isPlain = true;
      await refresh();
      await openCapture();
      fireEvent.click(screen.getByTestId(`capture-target-${typedFor}`));
      type('Kupić żółty ser');
      await closeCapture();
      expect(stored()).toBe('Kupić żółty ser');

      server.isPlain = false;
      server.open = true;
      await refresh();
      await openCapture();
      fireEvent.click(screen.getByTestId('capture-target-journal'));
      await act(async () => {});
      expect(stored()).toBeNull();
      await closeCapture();
      server.open = false;
      await server.emit({ type: 'encryption.locked', byHand: true });
      await openCapture();
      expect(field().value).toBe('Kupić żółty ser');
    },
    30_000,
  );

  it('a stored draft outlives its notebook’s place on the list, and goes with its files', async () => {
    await openApp();
    const home = state().vaultPath;
    await openNotebook(OTHER);
    await openCapture();
    type('Kupić żółty ser');
    await closeCapture();
    const remove = async (isDeleted: boolean) => {
      await openNotebook(home);
      await act(async () => void (await state().deleteVault(OTHER, isDeleted)));
    };
    await remove(false);
    await openNotebook(OTHER);
    await openCapture();
    expect(field().value).toBe('Kupić żółty ser');
    await closeCapture();
    // Made with "Create" in the folder of a notebook of the list, it is that one.
    await openNotebook(home);
    await act(async () => void (await state().createVault('Inny', OTHER)));
    await openCapture();
    expect(field().value).toBe('Kupić żółty ser');
    await closeCapture();

    await remove(true);
    await openNotebook(OTHER);
    await openCapture();
    expect(field().value).toBe('');
    expect(stored()).toBeNull();
  }, 30_000);

  it('what is typed in the documentation is for the notebook the user comes back to', async () => {
    const server = await openApp();
    await act(async () => void (await state().openDocsVault({ silent: true })));
    expect(state().isDocsVault).toBe(true);
    await openCapture();
    type('Prezent dla Łucji');
    // Nobody knows there whether today's page is encrypted.
    expect(stored()).toBeNull();
    // It is saved nowhere there, as whatever: the documentation is another notebook.
    const writes = () =>
      server.calls.filter(({ method }) =>
        /^(journal\.capture|tasks\.add|page\.(create|write|saveAttachment))$/.test(method),
      );
    for (const target of ['journal', 'page', 'task']) {
      fireEvent.click(screen.getByTestId(`capture-target-${target}`));
      fireEvent.click(screen.getByTestId('capture-save-btn'));
      expect(await screen.findByTestId('capture-error')).toHaveTextContent(
        'The documentation takes no notes.',
      );
    }
    expect(writes()).toEqual([]);
    expect(field().value).toBe('Prezent dla Łucji');
    fireEvent.click(screen.getByTestId('capture-target-journal'));
    await closeCapture();
    await act(async () => void (await state().openDocsVault({ toggle: true, silent: true })));
    expect(state().isDocsVault).toBe(false);
    server.open = true;
    await openCapture();
    expect(field().value).toBe('Prezent dla Łucji');
    expect(stored()).toBeNull();
    fireEvent.click(screen.getByTestId('capture-save-btn'));
    await waitFor(() => expect(screen.queryByTestId('quick-capture')).toBeNull());
    expect(server.calls).toContainEqual({
      method: 'journal.capture',
      params: { text: 'Prezent dla Łucji' },
    });
  }, 30_000);

  it.each(['journal', 'task', 'page'])('a %s that was saved is not saved twice when only the reading fails', async (target) => {
    const server = await openApp();
    server.open = true;
    await openCapture('Kupić żłobek');
    fireEvent.click(screen.getByTestId(`capture-target-${target}`));
    const read = state().refreshCoreData;
    act(() =>
      useAppStore.setState({
        refreshCoreData: () => {
          const failed = Promise.reject(new Error('dysk zajęty'));
          // (Others read the notebook too, and do not ask how it went.)
          failed.catch(() => {});
          return failed;
        },
      }),
    );
    fireEvent.click(screen.getByTestId('capture-save-btn'));
    await waitFor(() => expect(screen.queryByTestId('quick-capture')).toBeNull());
    act(() => useAppStore.setState({ refreshCoreData: read }));
    const made = server.calls.filter(({ method }) =>
      ['journal.capture', 'tasks.add', 'page.create'].includes(method),
    );
    expect(made).toHaveLength(1);
    await openCapture();
    expect(field().value).toBe('');
  }, 30_000);

  it('another try adds only the tasks that are not added yet', async () => {
    const server = await openApp();
    server.open = true;
    await openCapture('Jeden\n\nDwa\nTrzy');
    fireEvent.click(screen.getByTestId('capture-target-task'));
    const { addTask } = state();
    const add = vi.fn(async (text: string) => {
      if (text === 'Dwa' && add.mock.calls.length === 2) throw new Error('dysk zajęty');
    });
    act(() => useAppStore.setState({ addTask: add }));
    fireEvent.click(screen.getByTestId('capture-save-btn'));
    await screen.findByTestId('capture-error');
    expect(field().value).toBe('Dwa\nTrzy');
    fireEvent.click(screen.getByTestId('capture-save-btn'));
    await waitFor(() => expect(screen.queryByTestId('quick-capture')).toBeNull());
    act(() => useAppStore.setState({ addTask }));
    expect(add.mock.calls.map(([text]) => text)).toEqual(['Jeden', 'Dwa', 'Dwa', 'Trzy']);
  }, 30_000);

  it('what is typed after midnight is not stored before the new day is known', async () => {
    const server = await openApp();
    server.isPlain = true;
    await refresh();
    server.isPlain = false;
    const read = state().refreshCoreData;
    let isFailing = true;
    act(() =>
      useAppStore.setState({
        refreshCoreData: async () => (isFailing ? undefined : read()),
      }),
    );
    vi.useFakeTimers({ toFake: ['Date'], now: Date.now() + 24 * 3_600_000 });
    try {
      await openCapture();
      type('Prezent dla Łucji');
      expect(stored()).toBeNull();
      // (The first reading failed.)
      isFailing = false;
      await act(async () => {});
      type('Prezent dla Łucji i Zosi');
      await waitFor(() => expect(state().journalDays.some((day) => day.encrypted)).toBe(true));
      expect(stored()).toBeNull();
      expect(field().value).toBe('Prezent dla Łucji i Zosi');

      // A plain new day has it stored, as ever.
      server.isPlain = true;
      vi.setSystemTime(Date.now() + 24 * 3_600_000);
      type('');
      type('Jawna myśl');
      await waitFor(() => expect(stored()).toBe('Jawna myśl'));
    } finally {
      vi.useRealTimers();
      act(() => useAppStore.setState({ refreshCoreData: read }));
    }
  }, 30_000);

  it('a draft leaves the disk once the shell says that its day is an encrypted one', async () => {
    const server = await openApp();
    server.isPlain = true;
    await refresh();
    await openCapture();
    type('Prezent dla Łucji');
    expect(stored()).toBe('Prezent dla Łucji');
    // The new day has a page made ahead; nothing has told the window.
    server.isPlain = false;
    fireEvent.click(screen.getByTestId('capture-target-journal'));
    fireEvent.click(screen.getByTestId('capture-save-btn'));
    expect(await screen.findByTestId('capture-error')).toHaveTextContent(DAY_IS_LOCKED);
    await waitFor(() => expect(stored()).toBeNull());
    expect(field().value).toBe('Prezent dla Łucji');
  }, 30_000);

  it('the days are read again when the user comes back on another one', async () => {
    const server = await openApp();
    server.isPlain = true;
    await refresh();
    await openCapture();
    type('Prezent dla Łucji');
    server.isPlain = false;
    fireEvent.focus(window);
    await act(async () => {});
    expect(stored()).toBe('Prezent dla Łucji');
    vi.useFakeTimers({ toFake: ['Date'], now: Date.now() + 24 * 3_600_000 });
    try {
      fireEvent.focus(window);
      await waitFor(() => expect(stored()).toBeNull());
    } finally {
      vi.useRealTimers();
    }
    expect(field().value).toBe('Prezent dla Łucji');
  }, 30_000);

  it('nothing of the text is left in the store after a lock', async () => {
    const server = await openApp();
    server.open = true;
    await act(async () => void (await state().openPage(server.todayId)));
    const command = { type: 'appendBlock', text: 'Prezent dla Łucji' } as const;
    await act(async () => void (await state().runEditorCommand(server.todayId, command)));
    const day = () => JSON.stringify(state().journalDays.find((it) => it.isToday));
    expect(day()).not.toContain('Prezent');
    const content = '- Zażółć gęślą jaźń\n';
    await act(async () => void (await state().savePageContent(server.todayId, content)));
    expect(day()).not.toContain('Zażółć');

    // One that an older answer put there goes with the lock.
    act(() =>
      useAppStore.setState(({ journalDays, activePage }) => ({
        journalDays: journalDays.map((it) =>
          it.isToday ? { ...it, blocks: activePage!.blocks } : it,
        ),
      })),
    );
    expect(day()).toContain('Zażółć');
    server.open = false;
    await server.emit({ type: 'encryption.locked', byHand: true });
    expect(day()).not.toContain('Zażółć');
  }, 30_000);

  it('the tray calendar names the lock and keeps the text', async () => {
    await openApp();
    render(<TrayCalendarBody host="modal" />);
    const input = await screen.findByTestId<HTMLInputElement>('tray-capture-input');
    fireEvent.change(input, { target: { value: 'Kupić żłobek' } });
    fireEvent.submit(input.closest('form')!);
    expect(await screen.findByText(DAY_IS_LOCKED)).toBeInTheDocument();
    expect(input.value).toBe('Kupić żłobek');
  }, 20_000);

  it('the tray calendar tells also of a day whose encrypted page came just now', async () => {
    await openApp();
    render(<TrayCalendarBody host="modal" />);
    const input = await screen.findByTestId<HTMLInputElement>('tray-capture-input');
    const message = 'Cannot write: the page of this day is encrypted';
    vi.spyOn(useAppStore.getState().client!, 'call').mockRejectedValueOnce(
      new RpcCallError(message, 'note_encrypted'),
    );
    fireEvent.change(input, { target: { value: 'Kupić żłobek' } });
    fireEvent.submit(input.closest('form')!);
    expect(await screen.findByText(message)).toBeInTheDocument();
  }, 20_000);

  it('a dictated text waits in its bar until the day takes it', async () => {
    const server = await openApp();
    let recognition: SpeechMock | null = null;
    vi.stubGlobal('SpeechRecognition', function Recognition() {
      recognition = { start: () => {}, stop: () => {} };
      return recognition;
    });
    await act(() => useAppStore.getState().navigate({ destination: 'journal' }));
    await screen.findByTestId('journal-day-today');
    act(() => useAppStore.getState().startDictation('editor'));
    await waitFor(() => expect(recognition).not.toBeNull());
    act(() => {
      recognition?.onresult?.({
        results: [{ isFinal: true, 0: { transcript: 'Zażółć gęślą jaźń' } }],
      });
    });
    const insert = screen.getByTestId('dictation-insert');
    const messages = () => useAppStore.getState().toasts.map((toast) => toast.message);
    fireEvent.click(insert);
    await waitFor(() =>
      expect(messages()).toEqual([
        'This page is locked. Unlock it, then insert the dictated text.',
      ]),
    );
    expect(screen.getByTestId('dictation-bar')).toHaveTextContent('Zażółć gęślą jaźń');
    await waitFor(() => expect(insert).toBeEnabled());

    server.open = true;
    fireEvent.click(insert);
    await waitFor(() => expect(messages()).toContain('Dictation inserted'));
    expect(screen.getByTestId('dictation-bar')).not.toHaveTextContent('Zażółć');
  }, 20_000);
});
