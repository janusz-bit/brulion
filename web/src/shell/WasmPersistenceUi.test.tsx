import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { loadLanguage } from '@/i18n';
import {
  BrulionClient,
  createMockTransport,
  type PersistenceBlock,
  type UiLanguage,
  type WasmPersistenceState,
  type WasmSnapshotPersistence,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { WasmPersistenceGate } from './WasmPersistenceGate';

function fakePersistence(blocked: PersistenceBlock | null, saveError: string | null = null) {
  let state: WasmPersistenceState = { blocked, saveError, generation: 0 };
  const listeners = new Set<() => void>();
  const api = {
    restoreStatus: 'corrupt' as const,
    restoreError: null,
    getState: () => state,
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    storedSnapshot: vi.fn(async (): Promise<string | null> => null),
    currentSnapshot: vi.fn((): string | null => null),
    retry: vi.fn(async () => {}),
    retrySave: vi.fn(async () => {}),
    startFresh: vi.fn(async () => {}),
    takeOver: vi.fn(async () => {}),
    flush: vi.fn(async () => {}),
    clear: vi.fn(async () => {}),
    dispose: vi.fn(),
  } satisfies WasmSnapshotPersistence;
  return {
    api,
    set(next: Partial<WasmPersistenceState>) {
      state = { ...state, ...next };
      act(() => {
        for (const listener of Array.from(listeners)) listener();
      });
    },
  };
}

const unrestorable: PersistenceBlock = {
  kind: 'unrestorable',
  error: 'Unsupported vault snapshot version: 2 (expected 1)',
  storedAvailable: true,
};
const loadError: PersistenceBlock = {
  kind: 'load_error',
  error: 'Failed to open IndexedDB "brulion-wasm"',
  storedAvailable: false,
};
const otherTab: PersistenceBlock = { kind: 'other_tab', error: null, storedAvailable: false };
const stale: PersistenceBlock = { kind: 'stale', error: null, storedAvailable: false };

async function useLanguage(language: UiLanguage) {
  await loadLanguage(language);
  act(() => {
    useAppStore.setState({ language });
  });
}

/** What the dialog handed to the browser as downloads: file name and text. */
function captureDownloads() {
  const blobs = new Map<string, Blob>();
  const downloads: Array<{ name: string; text: Promise<string> }> = [];
  const readText = (blob: Blob) =>
    new Promise<string>((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(String(reader.result));
      reader.onerror = () => reject(reader.error);
      reader.readAsText(blob);
    });
  Object.defineProperty(URL, 'createObjectURL', {
    configurable: true,
    value: (blob: Blob) => {
      const url = `blob:test/${blobs.size}`;
      blobs.set(url, blob);
      return url;
    },
  });
  Object.defineProperty(URL, 'revokeObjectURL', { configurable: true, value: () => {} });
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
    downloads.push({ name: this.download, text: readText(blobs.get(this.href)!) });
  });
  return downloads;
}

beforeEach(async () => {
  window.localStorage.clear();
  await useLanguage('en');
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('WasmPersistenceGate', () => {
  it('shows nothing while this tab saves normally', () => {
    const { api } = fakePersistence(null);
    const { container } = render(<WasmPersistenceGate persistence={api} />);
    expect(container).toBeEmptyDOMElement();
    expect(screen.queryByTestId('persistence-dialog')).not.toBeInTheDocument();
  });

  it.each([
    [
      'en',
      'The stored notebook cannot be opened',
      ['Download the stored notebook', 'Start fresh', 'Retry'],
      'Reported error',
    ],
    [
      'pl',
      'Zapisanego brulionu nie da się otworzyć',
      ['Pobierz zapisany brulion', 'Zacznij od nowa', 'Spróbuj ponownie'],
      'Zgłoszony błąd',
    ],
    [
      'de',
      'Das gespeicherte Notizbuch lässt sich nicht öffnen',
      ['Gespeichertes Notizbuch herunterladen', 'Neu beginnen', 'Erneut versuchen'],
      'Gemeldeter Fehler',
    ],
  ] as const)('the recovery dialog in %s', async (language, title, buttons, errorLabel) => {
    await useLanguage(language);
    const { api } = fakePersistence(unrestorable);
    render(<WasmPersistenceGate persistence={api} />);

    const dialog = await screen.findByRole('alertdialog', { name: title });
    expect(within(dialog).getByRole('heading', { name: title })).toBeInTheDocument();
    expect(screen.getByTestId('persistence-dialog')).toHaveAttribute('data-kind', 'unrestorable');
    expect(within(dialog).getAllByRole('button').map((button) => button.textContent)).toEqual(buttons);
    const error = within(dialog).getByTestId('persistence-error');
    expect(error).toHaveTextContent(errorLabel);
    expect(error).toHaveTextContent('Unsupported vault snapshot version: 2 (expected 1)');
  });

  it.each([
    ['en', 'The notebook stored in this browser could not be read', "The browser's storage did not open"],
    ['pl', 'Nie udało się odczytać brulionu zapisanego w tej przeglądarce', 'Pamięć przeglądarki się nie otworzyła'],
    [
      'de',
      'Das in diesem Browser gespeicherte Notizbuch konnte nicht gelesen werden',
      'Der Speicher des Browsers ließ sich nicht öffnen',
    ],
  ] as const)('an unread storage is explained apart from a damaged snapshot in %s', async (language, title, body) => {
    await useLanguage(language);
    const { api } = fakePersistence(loadError);
    render(<WasmPersistenceGate persistence={api} />);

    const dialog = await screen.findByRole('alertdialog', { name: title });
    expect(dialog).toHaveTextContent(body);
    expect(dialog).toHaveTextContent('Failed to open IndexedDB "brulion-wasm"');
    expect(screen.getByTestId('persistence-dialog')).toHaveAttribute('data-kind', 'load_error');
  });

  it.each([
    ['en', 'Brulion is open in another tab', 'This tab is paused.', 'Use it here'],
    ['pl', 'Brulion jest otwarty w innej karcie', 'Ta karta jest wstrzymana.', 'Używaj tutaj'],
    ['de', 'Brulion ist in einem anderen Tab geöffnet', 'Dieser Tab ist angehalten.', 'Hier verwenden'],
  ] as const)('the other-tab notice in %s takes over on its one button', async (language, title, body, action) => {
    await useLanguage(language);
    const { api } = fakePersistence(otherTab);
    render(<WasmPersistenceGate persistence={api} />);

    const dialog = await screen.findByRole('alertdialog', { name: title });
    expect(dialog).toHaveTextContent(body);
    expect(within(dialog).queryByTestId('persistence-error')).not.toBeInTheDocument();
    const buttons = within(dialog).getAllByRole('button');
    expect(buttons.map((button) => button.textContent)).toEqual([action]);
    fireEvent.click(buttons[0]!);
    await waitFor(() => expect(api.takeOver).toHaveBeenCalledTimes(1));
    expect(api.startFresh).not.toHaveBeenCalled();
  });

  it('cannot be dismissed: Escape and a click beside it leave it open and choose nothing', async () => {
    const { api } = fakePersistence(unrestorable);
    render(<WasmPersistenceGate persistence={api} />);
    const dialog = await screen.findByRole('alertdialog');

    fireEvent.keyDown(document, { key: 'Escape' });
    fireEvent.keyDown(dialog, { key: 'Escape' });
    fireEvent.mouseDown(dialog.parentElement!);
    expect(screen.getByRole('alertdialog')).toBeInTheDocument();
    expect(api.retry).not.toHaveBeenCalled();
    expect(api.startFresh).not.toHaveBeenCalled();
    expect(api.takeOver).not.toHaveBeenCalled();
  });

  it('Retry and Start fresh call the persistence; a failure is said and the dialog stays', async () => {
    await useLanguage('pl');
    const { api } = fakePersistence(unrestorable);
    api.startFresh.mockRejectedValueOnce(new Error('Brak miejsca: limit pamięci'));
    render(<WasmPersistenceGate persistence={api} />);
    await screen.findByRole('alertdialog');

    fireEvent.click(screen.getByTestId('persistence-retry'));
    await waitFor(() => expect(api.retry).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(screen.getByTestId('persistence-retry')).toBeEnabled());

    fireEvent.click(screen.getByTestId('persistence-start-fresh'));
    const failure = await screen.findByTestId('persistence-failure');
    expect(failure).toHaveTextContent('To się nie udało: Brak miejsca: limit pamięci');
    expect(failure).toHaveAttribute('role', 'alert');
    expect(screen.getByRole('alertdialog')).toBeInTheDocument();

    fireEvent.click(screen.getByTestId('persistence-start-fresh'));
    await waitFor(() => expect(api.startFresh).toHaveBeenCalledTimes(2));
    await waitFor(() => expect(screen.queryByTestId('persistence-failure')).not.toBeInTheDocument());
  });

  it('downloads the stored notebook exactly as it is stored', async () => {
    const downloads = captureDownloads();
    const stored = '{"version":2,"files":{"Zażółć gęślą jaźń.md":{"encoding":"utf8","data":"ąćęłńóśźż"}}}';
    const { api } = fakePersistence(unrestorable);
    api.storedSnapshot.mockResolvedValue(stored);
    render(<WasmPersistenceGate persistence={api} />);
    await screen.findByRole('alertdialog');

    fireEvent.click(screen.getByTestId('persistence-download'));
    await waitFor(() => expect(downloads).toHaveLength(1));
    expect(downloads[0]!.name).toMatch(/^brulion-stored-notebook-\d{4}-\d{2}-\d{2}\.json$/);
    expect(await downloads[0]!.text).toBe(stored);
    // A download chooses nothing.
    expect(api.retry).not.toHaveBeenCalled();
    expect(api.startFresh).not.toHaveBeenCalled();
    expect(screen.getByRole('alertdialog')).toBeInTheDocument();
  });

  it('says so when the stored notebook still cannot be read for a download', async () => {
    const downloads = captureDownloads();
    await useLanguage('de');
    const { api } = fakePersistence(loadError);
    api.storedSnapshot.mockRejectedValue(new Error('IndexedDB blocked'));
    render(<WasmPersistenceGate persistence={api} />);
    await screen.findByRole('alertdialog');

    fireEvent.click(screen.getByTestId('persistence-download'));
    expect(await screen.findByTestId('persistence-failure')).toHaveTextContent(
      'Das gespeicherte Notizbuch konnte nicht gelesen werden: IndexedDB blocked',
    );
    expect(downloads).toHaveLength(0);
  });

  it("a refused save offers this tab's copy and the newer notebook", async () => {
    const downloads = captureDownloads();
    await useLanguage('pl');
    const { api } = fakePersistence(stale);
    api.currentSnapshot.mockReturnValue('{"version":1,"files":{"Łąka.md":{"encoding":"utf8","data":"źdźbło"}}}');
    render(<WasmPersistenceGate persistence={api} />);

    const dialog = await screen.findByRole('alertdialog', { name: 'Inna karta zapisała nowszy brulion' });
    expect(within(dialog).getAllByRole('button').map((button) => button.textContent)).toEqual([
      'Pobierz kopię z tej karty',
      'Wczytaj nowszy brulion',
    ]);
    fireEvent.click(screen.getByTestId('persistence-download-current'));
    await waitFor(() => expect(downloads).toHaveLength(1));
    expect(await downloads[0]!.text).toContain('źdźbło');
    expect(api.takeOver).not.toHaveBeenCalled();

    fireEvent.click(screen.getByTestId('persistence-take-over'));
    await waitFor(() => expect(api.takeOver).toHaveBeenCalledTimes(1));
  });

  it('closes when saving resumes and loads the app state again after the notebook was replaced', async () => {
    const bootstrap = vi.fn(async () => {});
    const original = useAppStore.getState().bootstrap;
    useAppStore.setState({ bootstrap });
    try {
      const persistence = fakePersistence(otherTab);
      render(<WasmPersistenceGate persistence={persistence.api} />);
      await screen.findByRole('alertdialog');
      expect(bootstrap).not.toHaveBeenCalled();

      persistence.set({ blocked: null, generation: 1 });
      expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument();
      expect(bootstrap).toHaveBeenCalledTimes(1);

      // Start fresh: saving resumes with the notebook already on screen, nothing to load.
      persistence.set({ blocked: unrestorable });
      await screen.findByRole('alertdialog');
      persistence.set({ blocked: null });
      expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument();
      expect(bootstrap).toHaveBeenCalledTimes(1);
    } finally {
      useAppStore.setState({ bootstrap: original });
    }
  });

  it.each([
    [
      'en',
      'The notebook could not be saved in this browser',
      'Browser storage may be full or unavailable.',
      ['Export snapshot (JSON)', 'Retry'],
      'Reported error',
    ],
    [
      'pl',
      'Nie udało się zapisać brulionu w tej przeglądarce',
      'Pamięć przeglądarki może być pełna lub niedostępna.',
      ['Eksportuj migawkę (JSON)', 'Spróbuj ponownie'],
      'Zgłoszony błąd',
    ],
    [
      'de',
      'Das Notizbuch konnte in diesem Browser nicht gespeichert werden',
      'Der Browser-Speicher ist möglicherweise voll oder nicht verfügbar.',
      ['Snapshot exportieren (JSON)', 'Erneut versuchen'],
      'Gemeldeter Fehler',
    ],
  ] as const)(
    'shows a non-blocking save-failure notice in %s with Export snapshot (JSON) and Retry',
    async (language, title, bodyExcerpt, buttons, errorLabel) => {
      await useLanguage(language);
      const { api } = fakePersistence(null, 'The quota has been exceeded.');
      render(<WasmPersistenceGate persistence={api} />);

      const banner = await screen.findByTestId('persistence-save-error');
      expect(banner).toHaveAttribute('role', 'alert');
      expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument();
      expect(screen.queryByTestId('persistence-scrim')).not.toBeInTheDocument();
      expect(banner).toHaveTextContent(title);
      expect(banner).toHaveTextContent(bodyExcerpt);
      const detail = within(banner).getByTestId('persistence-save-error-detail');
      expect(detail).toHaveTextContent(errorLabel);
      expect(detail).toHaveTextContent('The quota has been exceeded.');
      expect(within(banner).getAllByRole('button').map((button) => button.textContent)).toEqual(buttons);
    },
  );

  it('save-failure notice exports the current snapshot JSON, retries saving, and disappears when the error clears', async () => {
    const downloads = captureDownloads();
    const currentJson =
      '{"version":1,"vaultPath":"/brulion-web","files":{"Zażółć gęślą jaźń.md":{"encoding":"utf8","data":"ąćęłńóśźż"}}}';
    const persistence = fakePersistence(null, 'QuotaExceededError');
    persistence.api.currentSnapshot.mockReturnValue(currentJson);
    render(<WasmPersistenceGate persistence={persistence.api} />);

    await screen.findByTestId('persistence-save-error');

    // Export downloads the current in-memory snapshot JSON and leaves the notice visible.
    fireEvent.click(screen.getByTestId('persistence-save-export'));
    await waitFor(() => expect(downloads).toHaveLength(1));
    expect(downloads[0]!.name).toMatch(/^brulion-snapshot-\d{4}-\d{2}-\d{2}\.json$/);
    expect(await downloads[0]!.text).toBe(currentJson);
    expect(screen.getByTestId('persistence-save-error')).toBeInTheDocument();

    // Retry calls retrySave(); the notice stays while saveError is still set.
    fireEvent.click(screen.getByTestId('persistence-save-retry'));
    await waitFor(() => expect(persistence.api.retrySave).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(screen.getByTestId('persistence-save-retry')).toBeEnabled());
    expect(screen.getByTestId('persistence-save-error')).toBeInTheDocument();

    // Once saving succeeds and saveError clears, the notice disappears.
    persistence.set({ saveError: null });
    expect(screen.queryByTestId('persistence-save-error')).not.toBeInTheDocument();
  });
});

describe('App with the browser persistence', () => {
  afterEach(() => {
    useAppStore.getState().dispose();
  });

  it('shows the recovery dialog over the app when saving is blocked at the start', async () => {
    const { api } = fakePersistence(unrestorable);
    render(<App client={new BrulionClient(createMockTransport())} persistence={api} />);
    expect(await screen.findByTestId('persistence-dialog')).toHaveAttribute('data-kind', 'unrestorable');
    expect(screen.getByRole('alertdialog')).toHaveAttribute('aria-modal', 'true');
  });

  it('shows the non-blocking save-failure notice alongside the app shell when saving fails', async () => {
    const persistence = fakePersistence(null, 'QuotaExceededError');
    render(<App client={new BrulionClient(createMockTransport())} persistence={persistence.api} />);
    await waitFor(() => expect(useAppStore.getState().ready).toBe(true));
    expect(await screen.findByTestId('persistence-save-error')).toHaveAttribute('role', 'alert');
    expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument();
    persistence.set({ saveError: null });
    expect(screen.queryByTestId('persistence-save-error')).not.toBeInTheDocument();
  });

  it('shows no dialog without a persistence (desktop, Android) or with one that saves', async () => {
    const { api } = fakePersistence(null);
    const { unmount } = render(<App client={new BrulionClient(createMockTransport())} persistence={api} />);
    await waitFor(() => expect(useAppStore.getState().ready).toBe(true));
    expect(screen.queryByTestId('persistence-dialog')).not.toBeInTheDocument();
    unmount();

    render(<App client={new BrulionClient(createMockTransport())} />);
    await waitFor(() => expect(useAppStore.getState().ready).toBe(true));
    expect(screen.queryByTestId('persistence-dialog')).not.toBeInTheDocument();
  });
});
